import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import "@fontsource-variable/figtree";
import "@fontsource-variable/figtree/wght-italic.css";
import "@fontsource-variable/unbounded";
import "@fontsource-variable/martian-mono";
import "./styles/tokens.css";
import "./styles/base.css";
import { ApiFailure } from "./client";
import { App } from "./shell/Shell";

// A refused token stays refused, so only other failures are tried again.
const retry = (failures: number, error: Error) =>
  failures < 1 && !(error instanceof ApiFailure && error.status === 401);
const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry } } });

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={client}>
      <App />
    </QueryClientProvider>
  </StrictMode>,
);
