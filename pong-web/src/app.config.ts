import type { AppConfig, Authz } from "@/lib/app-config";
import { BUILTIN_MENUS, BUILTIN_PERM_URNS } from "@/components/layout/builtin-menus";

/** pong 外壳差异；拨测目标、试跑与通知目标请求留在本仓领域模块。 */
export const appConfig: AppConfig = {
  code: "pong",
  scopeClass: "pong-federated",
  brandName: "网络拨测中心",
  brandSubtitle: "目标 · 分组 · 拨测记录",
  footerName: "PONG",
  footerDescription: "网络可达 · 协议断言 · 异常感知",
  commandBrand: "pong-web",
  shellPrefsKey: "pong.shell.collapsed",
  renderRootMenu: true,
  homePath: null,
  authzFallback: (userId: string, reason: string): Authz | null => {
    if (!import.meta.env.DEV) return null;
    return {
      userId,
      roles: [],
      perms: [],
      menus: BUILTIN_MENUS,
      permUrns: BUILTIN_PERM_URNS,
      scopes: [],
      loadedAt: String(Date.now()),
      ephemeral: true,
      reason,
    } as Authz;
  },
  authzNotice: (authz: Authz): string | null =>
    authz.ephemeral
      ? "adm 暂不可用，当前以开发内置菜单运行；动态菜单与页面授权请启动 adm-svr。"
      : null,
  headerAccessory: null,
  fullBleed: null,
};
