use std::path::PathBuf;
use workspace_service::Service;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let command = args
        .next()
        .ok_or("use init|serve --state <directory> --pipe <name>")?;
    let mut state = None;
    let mut pipe = None;
    while let Some(option) = args.next() {
        match option.as_str() {
            "--state" if state.is_none() => {
                state = Some(PathBuf::from(args.next().ok_or("missing state")?))
            }
            "--pipe" if pipe.is_none() => pipe = Some(args.next().ok_or("missing pipe")?),
            _ => return Err("invalid or duplicate option".into()),
        }
    }
    let state = state.ok_or("state required")?;
    let pipe = pipe.ok_or("pipe required")?;
    match command.as_str() {
        "init" => {
            #[cfg(windows)]
            let _listener = workspace_service::windows::create_pipe(&pipe, true)?;
            let service = Service::open(&state, &pipe)?;
            println!("{}", service.initialize_manager()?.display());
        }
        "serve" => {
            #[cfg(windows)]
            workspace_service::run_host(&state, &pipe).await?;
            #[cfg(not(windows))]
            return Err("Windows required".into());
        }
        _ => return Err("unknown command".into()),
    }
    Ok(())
}
