import { useEffect } from "react";
import { MemoryRouter, useLocation, useNavigate } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { AppRoutes } from "@/App";
import "@/app-navigation";
import { AuthProvider, useAuth } from "@/auth/AuthContext";
import { useScopedAppMenus } from "@/components/layout/use-shell-apps";
import { AuditDialogHost } from "@/components/ui/compat";
import { ConfirmProvider, ToastProvider, setOverlayPortalHost } from "@/components/ui/overlay";
import { markFederated } from "@/lib/shell";
import { titleOfPath } from "./title";
import "@/styles.css";
import "@/styles/global.css";
import "./federation.css";

export interface PongFederatedProps {
  theme?: "light" | "dark";
  initialPath?: string;
  onRoute?: (path: string, title: string) => void;
  navRef?: { current: { go: (path: string) => void } | null };
}

markFederated();

function RouteReporter({ onRoute }: { onRoute?: PongFederatedProps["onRoute"] }) {
  const { pathname } = useLocation();
  const { authz } = useAuth();
  const { menus: scopedMenus } = useScopedAppMenus(authz?.menus, authz?.ephemeral === true);
  const title = titleOfPath(pathname, scopedMenus);
  useEffect(() => {
    if (pathname === "/login") return;
    onRoute?.(pathname, title);
  }, [pathname, title, onRoute]);
  return null;
}

function NavBridge({ navRef }: { navRef?: PongFederatedProps["navRef"] }) {
  const navigate = useNavigate();
  useEffect(() => {
    if (!navRef) return;
    navRef.current = { go: (path: string) => navigate(path, { replace: true }) };
    return () => {
      navRef.current = null;
    };
  }, [navRef, navigate]);
  return null;
}

const queryClient = new QueryClient({
  defaultOptions: { queries: { retry: 1, staleTime: 10_000, refetchOnWindowFocus: false } },
});

export default function PongFederatedApp({
  theme = "light",
  initialPath = "/",
  onRoute,
  navRef,
}: PongFederatedProps) {
  const entry = initialPath.startsWith("/") ? initialPath : "/";
  return (
    <div
      className="pong-federated"
      data-theme={theme}
      ref={(node) => setOverlayPortalHost(node)}
    >
      <QueryClientProvider client={queryClient}>
        <MemoryRouter initialEntries={[entry]}>
          <AuthProvider>
            <ToastProvider>
              <ConfirmProvider>
                <RouteReporter onRoute={onRoute} />
                <NavBridge navRef={navRef} />
                <AppRoutes />
                <AuditDialogHost />
              </ConfirmProvider>
            </ToastProvider>
          </AuthProvider>
        </MemoryRouter>
      </QueryClientProvider>
    </div>
  );
}
