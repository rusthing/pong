import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter, HashRouter } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { AuthProvider } from "@/auth/AuthContext";
import { AuditDialogHost } from "@/components/ui/compat";
import { ConfirmProvider, ToastProvider } from "@/components/ui/overlay";
import App from "@/App";
import "@/app-navigation";
import "./styles.css";
import "./styles/global.css";

const basename = import.meta.env.BASE_URL.replace(/\/$/, "") || "/";
const useHashRouter = import.meta.env.VITE_ROUTER === "hash";
const queryClient = new QueryClient({
  defaultOptions: { queries: { retry: 1, staleTime: 10_000, refetchOnWindowFocus: false } },
});

const tree = (
  <QueryClientProvider client={queryClient}>
    <AuthProvider>
      <ToastProvider>
        <ConfirmProvider>
          <App />
          <AuditDialogHost />
        </ConfirmProvider>
      </ToastProvider>
    </AuthProvider>
  </QueryClientProvider>
);

const root = document.getElementById("root") as HTMLElement;
root.classList.add("pong-federated");

createRoot(root).render(
  <StrictMode>
    {useHashRouter ? <HashRouter>{tree}</HashRouter> : <BrowserRouter basename={basename}>{tree}</BrowserRouter>}
  </StrictMode>,
);
