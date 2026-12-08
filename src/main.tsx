import ReactDOM from "react-dom/client";
import React, { lazy, Suspense } from "react";
import { initializeInterfaceStyle } from "./lib/interface-style";
import { createBrowserRouter, RouterProvider } from "react-router";
import {
  StartupError,
  StartupLoading,
} from "./components/framework/StartupStatus";

initializeInterfaceStyle();
const App = lazy(() => import("./App").then(({ App }) => ({ default: App })));
const router = createBrowserRouter([
  {
    path: "*",
    element: (
      <Suspense fallback={<StartupLoading />}>
        <App />
      </Suspense>
    ),
    errorElement: <StartupError />,
  },
]);

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <RouterProvider router={router} />
  </React.StrictMode>
);
