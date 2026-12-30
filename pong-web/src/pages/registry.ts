import type { ComponentType } from "react";
import Dashboard from "@/pages/Dashboard";
import TargetPage from "@/pages/targets";
import NotifyPage from "@/pages/notify";
import RunPage from "@/pages/runs";

/** 全部菜单 cp 与直达地址的唯一登记处。 */
export const PAGE_COMPONENTS: Record<string, ComponentType> = {
  overview: Dashboard,
  targets: TargetPage,
  runs: RunPage,
  notify: NotifyPage,
};

/** 页面主查询使用真实 GET URN；根资源 URN 可覆盖其 page/tree 子资源授权。 */
export const PAGE_PERMS: Record<string, string> = {
  overview: "GET:/pong/target/overview",
  targets: "GET:/pong/target/page-by-group",
  runs: "GET:/pong/target/runs",
};

/** 跨服务通知页没有单一 pong 页面 URN，明确记录实际依赖。 */
export const PAGE_PERM_EXCEPTIONS: Record<string, string> = {
  notify: "通知页先读取 GET:/pong/target/list，再使用 msg-svr 的 /msg/message/list、/msg/message-target/list、/msg/message-target-channel/list、/msg/target-category/list、/msg/target-category-channel/list 与 /msg/channel/list；pong route.jsonl 不含这些跨服务 URN，页面授权需核对 msg 菜单/权限或网关统一策略",
};

/** 后端菜单未及时下发时仍保留直达入口；path 为去掉前导斜杠的路由。 */
export const STATIC_ROUTES: Array<{ path: string; component: string }> = [
  { path: "targets", component: "targets" },
  { path: "runs", component: "runs" },
  { path: "notify", component: "notify" },
];

export const LEGACY_COMPONENT_ALIASES: Record<string, string> = {};
/** 目标分组已并入拨测目标页，旧地址回落到目标页。 */
export const LEGACY_PATH_REDIRECTS: Record<string, string> = {
  "/groups": "/targets?tab=groups",
};

export function resolveComponent(component?: string): ComponentType | undefined {
  if (!component) return undefined;
  return PAGE_COMPONENTS[component] ?? PAGE_COMPONENTS[LEGACY_COMPONENT_ALIASES[component]];
}

export function isRegisteredComponent(component?: string): boolean {
  return Boolean(resolveComponent(component));
}
