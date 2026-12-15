import { createElement, useMemo } from "react";
import { Link, Navigate, Route, Routes } from "react-router-dom";
import { Puzzle } from "lucide-react";
import { useAuth } from "@/auth/AuthContext";
import { RequireAuth, RequirePerm } from "@/auth/RequireAuth";
import { AppShell } from "@/components/layout/AppShell";
import { useScopedAppMenus } from "@/components/layout/use-shell-apps";
import { Badge, Button, EmptyState, PageHeader, Panel, Spinner } from "@/components/ui/primitives";
import { LoginPage } from "@/pages/LoginPage";
import { ProfilePage } from "@/pages/ProfilePage";
import { NotFoundPage } from "@/pages/NotFoundPage";
import { appConfig } from "@/app.config";
import {
  LEGACY_PATH_REDIRECTS,
  PAGE_PERMS,
  STATIC_ROUTES,
  resolveComponent,
} from "@/pages/registry";
import { isCrossShell } from "@/lib/shell";
import type { AdmMenuVo } from "@/lib/types";

function UnregisteredPage({ menu }: { menu: AdmMenuVo }) {
  return (
    <div>
      <PageHeader
        title={menu.name}
        subtitle="这个页面暂时还打不开。"
        actions={<Badge tone="warn">未登记页面</Badge>}
      />
      <Panel title="页面暂不可用" description="请让管理员核对菜单 component，或升级前端。">
        <div className="flex flex-col items-center gap-3 py-6 text-center">
          <div className="flex size-12 items-center justify-center rounded-full bg-warn-soft text-warn">
            <Puzzle size={22} />
          </div>
          <p className="max-w-md text-[12.5px] leading-relaxed text-muted">
            该入口不会出现在侧栏，其余菜单与功能不受影响。
          </p>
          <Link
            to="/"
            className="inline-flex h-9 items-center gap-2 rounded-lg border border-line-strong bg-surface px-3.5 text-[13px] font-medium text-ink hover:bg-sunken"
          >
            回到网络拨测中心
          </Link>
        </div>
      </Panel>
    </div>
  );
}

function NoMenuPage() {
  return (
    <EmptyState
      title="没有可见菜单"
      description="当前账号还没有 PONG 的菜单，请让管理员在 adm 的「角色 → 授权」里分配。"
    />
  );
}

function AuthzPendingPage() {
  return (
    <div className="flex flex-col items-center gap-3 py-16 text-center">
      <Spinner />
      <p className="text-[12.5px] text-muted">正在加载账号菜单与权限…</p>
    </div>
  );
}

function AuthzErrorPage({ message, onRetry }: { message?: string | null; onRetry: () => void }) {
  return (
    <EmptyState
      title="账号权限加载失败"
      description={message ? `无法读取账号权限信息：${message}。` : "页面与菜单暂时不可用。"}
      action={<Button variant="secondary" onClick={onRetry}>重新加载</Button>}
    />
  );
}

function LoginRoute() {
  const { session } = useAuth();
  return session ? <Navigate to="/" replace /> : <LoginPage />;
}

function renderMenu(menu: AdmMenuVo) {
  const component = resolveComponent(menu.component);
  if (!component) return <UnregisteredPage menu={menu} />;
  const page = createElement(component);
  const key = menu.component!;
  const perm = PAGE_PERMS[key];
  return perm ? <RequirePerm perm={perm}>{page}</RequirePerm> : page;
}

export function AppRoutes() {
  const { session, authz, authzError, authzLoading, authzFresh, refreshAuthz } = useAuth();
  const {
    menus: scopedMenus,
    pending: appsPending,
    error: appsError,
    retry: retryApps,
  } = useScopedAppMenus(authz?.menus, authz?.ephemeral === true);

  const menuRoutes = useMemo(() => {
    const seen = new Set<string>();
    const routes: Array<{ path: string; menu: AdmMenuVo }> = [];
    const sorted = [...scopedMenus].sort(
      (a, b) => a.treeCode.localeCompare(b.treeCode) || a.id.localeCompare(b.id),
    );
    for (const menu of sorted) {
      if (!menu.component || menu.linkType !== 1 || menu.enabled === false) continue;
      if (isCrossShell(menu)) continue;
      const path = menu.path.startsWith("/") ? menu.path.slice(1) : menu.path;
      if (!path || seen.has(path)) continue;
      seen.add(path);
      routes.push({ path, menu });
    }
    return routes;
  }, [scopedMenus]);

  const staticRoutes = useMemo(() => {
    const seen = new Set(menuRoutes.map((item) => item.path));
    return STATIC_ROUTES.filter((item) => !seen.has(item.path));
  }, [menuRoutes]);

  const rootMenu = useMemo(
    () =>
      scopedMenus.find(
        (menu) =>
          menu.path === "/" &&
          menu.linkType === 1 &&
          menu.enabled !== false &&
          !isCrossShell(menu),
      ) ?? null,
    [scopedMenus],
  );

  const defaultPath =
    menuRoutes
      .filter(({ menu }) => Boolean(resolveComponent(menu.component)))
      .map(({ menu }) => menu.path)
      .find((path) => path && path !== "/") ?? null;
  const pendingFallback = (authzLoading && !authz) || appsPending;
  const errorFallback = (Boolean(authzError) && !authz) || Boolean(appsError);
  const scopeErrorMessage = appsError instanceof Error ? appsError.message : undefined;
  const retryScope = () => {
    if (appsError) retryApps();
    else refreshAuthz();
  };
  const fallback = pendingFallback ? (
    <AuthzPendingPage />
  ) : errorFallback ? (
    <AuthzErrorPage message={scopeErrorMessage ?? authzError} onRetry={retryScope} />
  ) : (
    <NotFoundPage />
  );

  const indexElement = pendingFallback ? (
    <AuthzPendingPage />
  ) : errorFallback ? (
    <AuthzErrorPage message={scopeErrorMessage ?? authzError} onRetry={retryScope} />
  ) : rootMenu && appConfig.renderRootMenu ? (
    renderMenu(rootMenu)
  ) : defaultPath ? (
    <Navigate to={appConfig.homePath ?? defaultPath} replace />
  ) : (
    <NoMenuPage />
  );

  // 目录未就绪/失败时，静态业务路由和权限门也不能抢先渲染。
  const scopeGate = appsPending ? (
    <AuthzPendingPage />
  ) : appsError ? (
    <AuthzErrorPage message={scopeErrorMessage ?? authzError} onRetry={retryScope} />
  ) : null;
  if (scopeGate) return scopeGate;
  // 例外页可以没有单一 URN，但不能绕过当前 /me 的新鲜度门。
  if (session && !authzFresh) {
    return authzError
      ? <AuthzErrorPage message={authzError} onRetry={refreshAuthz} />
      : <AuthzPendingPage />;
  }

  return (
    <Routes>
      <Route path="/login" element={<LoginRoute />} />
      <Route element={<RequireAuth><AppShell /></RequireAuth>}>
        <Route index element={indexElement} />
        <Route path="profile" element={<ProfilePage />} />
        {menuRoutes.map(({ path, menu }) => (
          <Route key={menu.id} path={path} element={renderMenu(menu)} />
        ))}
        {staticRoutes.map(({ path, component }) => {
          const Page = resolveComponent(component)!;
          const perm = PAGE_PERMS[component];
          return (
            <Route
              key={path}
              path={path}
              element={perm ? <RequirePerm perm={perm}><Page /></RequirePerm> : <Page />}
            />
          );
        })}
        {Object.entries(LEGACY_PATH_REDIRECTS).map(([from, to]) => (
          <Route key={from} path={from.replace(/^\//, "")} element={<Navigate to={to} replace />} />
        ))}
        <Route path="*" element={fallback} />
      </Route>
      <Route path="*" element={<NotFoundPage />} />
    </Routes>
  );
}

export default function App() {
  return <AppRoutes />;
}
