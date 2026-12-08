use serde::{Deserialize, Serialize};

use crate::{Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModelConfig {
    pub endpoint: String,
    pub space: EmbeddingSpace,
    pub api_key_env: Option<String>,
    pub timeout_ms: u64,
}

impl ModelConfig {
    pub fn validate(&self, allow_cloud: bool) -> Result<()> {
        self.space.validate(allow_cloud)?;
        let url = reqwest::Url::parse(&self.endpoint)
            .map_err(|_| Error::InvalidInput("invalid embeddings endpoint".into()))?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !(100..=30000).contains(&self.timeout_ms)
        {
            return Err(Error::InvalidInput("endpoint must not contain credentials, query or fragment; timeout must be 100–30000ms".into()));
        }
        let local = url.host_str().is_some_and(|host| {
            host == "localhost"
                || host
                    .trim_matches(['[', ']'])
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        });
        if self.space.location == ModelLocation::Local
            && (!local || !["http", "https"].contains(&url.scheme()))
        {
            return Err(Error::InvalidInput(
                "local embeddings require a loopback endpoint".into(),
            ));
        }
        if self.space.location == ModelLocation::Cloud && url.scheme() != "https" {
            return Err(Error::InvalidInput("cloud embeddings require HTTPS".into()));
        }
        if self.api_key_env.as_ref().is_some_and(|name| {
            name.is_empty()
                || name.len() > 128
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                || name.as_bytes()[0].is_ascii_digit()
        }) {
            return Err(Error::InvalidInput(
                "invalid API key environment variable name".into(),
            ));
        }
        Ok(())
    }
}

pub struct CompatibleProvider {
    config: ModelConfig,
    client: reqwest::blocking::Client,
    ollama_native: bool,
}

impl CompatibleProvider {
    pub fn new(config: ModelConfig, allow_cloud: bool) -> Result<Self> {
        config.validate(allow_cloud)?;
        let ollama_native = reqwest::Url::parse(&config.endpoint)
            .is_ok_and(|url| url.path().trim_end_matches('/') == "/api/embed");
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(config.timeout_ms))
            .connect_timeout(std::time::Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(|_| Error::ModelUnavailable("HTTP client initialization failed".into()))?;
        Ok(Self {
            config,
            client,
            ollama_native,
        })
    }
}

impl EmbeddingProvider for CompatibleProvider {
    fn space(&self) -> &EmbeddingSpace {
        &self.config.space
    }

    fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
        use std::io::Read;
        if inputs.is_empty()
            || inputs.len() > 32
            || inputs.iter().map(String::len).sum::<usize>() > 512 * 1024
        {
            return Err(Error::InvalidInput(
                "embedding batch must contain 1–32 inputs, up to 512 KiB".into(),
            ));
        }
        let body = if self.ollama_native {
            serde_json::json!({"model":self.config.space.model,"input":inputs,"truncate":false})
        } else {
            serde_json::json!({
                "model": self.config.space.model, "input": inputs, "encoding_format": "float"
            })
        };
        let mut request = self.client.post(&self.config.endpoint).json(&body);
        if let Some(name) = &self.config.api_key_env {
            let key = std::env::var(name).map_err(|_| {
                Error::ModelUnavailable("API key environment variable is not set".into())
            })?;
            if key.is_empty() {
                return Err(Error::ModelUnavailable("API key is empty".into()));
            }
            request = request.bearer_auth(key);
        }
        let response = request
            .send()
            .map_err(|_| Error::ModelUnavailable("request failed or timed out".into()))?;
        if !response.status().is_success() {
            return Err(Error::ModelUnavailable(format!(
                "HTTP status {}",
                response.status().as_u16()
            )));
        }
        let mut bytes = Vec::new();
        response
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::ModelUnavailable("response read failed".into()))?;
        if bytes.len() > 4 * 1024 * 1024 {
            return Err(Error::ModelUnavailable("response too large".into()));
        }
        #[derive(Deserialize)]
        struct Entry {
            index: usize,
            embedding: Vec<f32>,
        }
        #[derive(Deserialize)]
        struct Response {
            data: Vec<Entry>,
        }
        if self.ollama_native {
            #[derive(Deserialize)]
            struct OllamaResponse {
                embeddings: Vec<Vec<f32>>,
            }
            let parsed: OllamaResponse = serde_json::from_slice(&bytes)
                .map_err(|_| Error::ModelUnavailable("invalid embeddings response".into()))?;
            if parsed.embeddings.len() != inputs.len() {
                return Err(Error::ModelUnavailable("provider count mismatch".into()));
            }
            for vector in &parsed.embeddings {
                validate_vector(vector, self.config.space.dimensions).map_err(|_| {
                    Error::ModelUnavailable("invalid response dimensions or vector".into())
                })?;
            }
            return Ok(parsed.embeddings);
        }
        let parsed: Response = serde_json::from_slice(&bytes)
            .map_err(|_| Error::ModelUnavailable("invalid embeddings response".into()))?;
        let mut output = vec![None; inputs.len()];
        for entry in parsed.data {
            if entry.index >= output.len() || output[entry.index].is_some() {
                return Err(Error::ModelUnavailable(
                    "invalid or duplicate response index".into(),
                ));
            }
            validate_vector(&entry.embedding, self.config.space.dimensions).map_err(|_| {
                Error::ModelUnavailable("invalid response dimensions or vector".into())
            })?;
            output[entry.index] = Some(entry.embedding);
        }
        output
            .into_iter()
            .map(|value| {
                value.ok_or_else(|| Error::ModelUnavailable("missing response index".into()))
            })
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelLocation {
    Local,
    Cloud,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EmbeddingSpace {
    pub provider: String,
    pub model: String,
    pub dimensions: usize,
    pub preprocessing: String,
    pub location: ModelLocation,
}

impl EmbeddingSpace {
    pub fn validate(&self, allow_cloud: bool) -> Result<()> {
        if self.location == ModelLocation::Cloud && !allow_cloud {
            return Err(Error::ModelPolicyDenied);
        }
        if self.provider.trim().is_empty()
            || self.model.trim().is_empty()
            || self.preprocessing.trim().is_empty()
            || !(1..=8192).contains(&self.dimensions)
        {
            return Err(Error::InvalidInput("invalid embedding space".into()));
        }
        Ok(())
    }
}

pub trait EmbeddingProvider {
    fn space(&self) -> &EmbeddingSpace;
    fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>>;
}

pub fn embed_checked(
    provider: &impl EmbeddingProvider,
    inputs: &[String],
    allow_cloud: bool,
) -> Result<Vec<Vec<f32>>> {
    provider.space().validate(allow_cloud)?;
    let vectors = provider.embed(inputs)?;
    if vectors.len() != inputs.len() {
        return Err(Error::InvalidInput(
            "embedding result count mismatch".into(),
        ));
    }
    for vector in &vectors {
        validate_vector(vector, provider.space().dimensions)?;
    }
    Ok(vectors)
}

pub fn validate_vector(vector: &[f32], dimensions: usize) -> Result<()> {
    if vector.len() != dimensions
        || vector.iter().any(|x| !x.is_finite())
        || vector.iter().all(|x| *x == 0.0)
    {
        return Err(Error::InvalidInput("invalid embedding vector".into()));
    }
    Ok(())
}

pub fn cosine(left: &[f32], right: &[f32]) -> f64 {
    let dot: f64 = left
        .iter()
        .zip(right)
        .map(|(a, b)| *a as f64 * *b as f64)
        .sum();
    let left_norm: f64 = left.iter().map(|v| (*v as f64).powi(2)).sum();
    let right_norm: f64 = right.iter().map(|v| (*v as f64).powi(2)).sum();
    dot / (left_norm.sqrt() * right_norm.sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    fn exchange_at(path: &str, status: &str, response: &str) -> Result<Vec<Vec<f32>>> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}{path}", listener.local_addr().unwrap());
        let native = path.trim_end_matches('/') == "/api/embed";
        let status = status.to_string();
        let response = response.to_string();
        let worker = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            let mut data = Vec::new();
            let mut bytes = [0; 4096];
            loop {
                let size = stream.read(&mut bytes).unwrap();
                if size == 0 {
                    break;
                }
                data.extend_from_slice(&bytes[..size]);
                if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&data[..end]).to_lowercase();
                    let length = headers
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:").map(str::trim))
                        .unwrap()
                        .parse::<usize>()
                        .unwrap();
                    if data.len() >= end + 4 + length {
                        let request: serde_json::Value =
                            serde_json::from_slice(&data[end + 4..]).unwrap();
                        if native {
                            assert!(request.get("encoding_format").is_none());
                            assert_eq!(request["truncate"], false);
                        } else {
                            assert_eq!(request["encoding_format"], "float");
                        }
                        assert_eq!(request["input"].as_array().unwrap().len(), 2);
                        break;
                    }
                }
            }
            write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
        });
        let provider = CompatibleProvider::new(
            ModelConfig {
                endpoint,
                space: EmbeddingSpace {
                    provider: "compatible".into(),
                    model: "mock".into(),
                    dimensions: 2,
                    preprocessing: "raw-chunk-v1".into(),
                    location: ModelLocation::Local,
                },
                api_key_env: None,
                timeout_ms: 3000,
            },
            false,
        )
        .unwrap();
        let result = embed_checked(&provider, &["甲".into(), "乙".into()], false);
        worker.join().unwrap();
        result
    }

    fn exchange(status: &str, response: &str) -> Result<Vec<Vec<f32>>> {
        exchange_at("/v1/embeddings", status, response)
    }

    #[test]
    fn ollama_native_validates_order_count_dimensions_and_protocol() {
        assert_eq!(
            exchange_at("/api/embed", "200 OK", r#"{"embeddings":[[1,0],[0,1]]}"#).unwrap(),
            vec![vec![1., 0.], vec![0., 1.]]
        );
        assert!(exchange_at("/api/embed/", "200 OK", r#"{"embeddings":[[1,0]]}"#).is_err());
        assert!(exchange_at("/api/embed", "200 OK", r#"{"embeddings":[[1],[0,1]]}"#).is_err());
        assert!(exchange_at("/api/embed", "200 OK", r#"{"embeddings":[[0,0],[0,1]]}"#).is_err());
        assert!(exchange_at(
            "/api/embed",
            "200 OK",
            r#"{"data":[{"index":0,"embedding":[1,0]},{"index":1,"embedding":[0,1]}]}"#
        )
        .is_err());
        assert!(exchange("200 OK", r#"{"embeddings":[[1,0],[0,1]]}"#).is_err());
        let error = exchange_at(
            "/api/embed",
            "400 Bad Request",
            r#"{"error":"PRIVATE_PROMPT_OR_KEY"}"#,
        )
        .unwrap_err();
        assert!(!error.to_string().contains("PRIVATE_PROMPT"));
    }

    #[test]
    fn compatible_http_restores_order_and_validates_protocol() {
        let result = exchange(
            "200 OK",
            r#"{"data":[{"index":1,"embedding":[0,1]},{"index":0,"embedding":[1,0]}]}"#,
        )
        .unwrap();
        assert_eq!(result, vec![vec![1., 0.], vec![0., 1.]]);
        assert!(matches!(
            exchange(
                "200 OK",
                r#"{"data":[{"index":0,"embedding":[1,0]},{"index":0,"embedding":[0,1]}]}"#
            ),
            Err(Error::ModelUnavailable(_))
        ));
        assert!(matches!(
            exchange("200 OK", r#"{"data":[{"index":0,"embedding":[1]}]}"#),
            Err(Error::ModelUnavailable(_))
        ));
        let error = exchange(
            "401 Unauthorized",
            r#"{"error":"DO_NOT_LEAK_RESPONSE_BODY"}"#,
        )
        .unwrap_err();
        assert!(!error.to_string().contains("DO_NOT_LEAK"));
    }
}
