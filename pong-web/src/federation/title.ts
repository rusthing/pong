import type { AdmMenuVo } from "@/lib/types";
import { PAGE_COMPONENTS } from "@/pages/registry";

const STATIC_TITLES: Record<string, string> = {
  "/": "网络拨测中心",
  "/profile": "个人中心",
  "/login": "登录",
};

const LOCAL_TITLES: Record<string, string> = {
  overview: "概览",
  targets: "拨测目标",
  groups: "目标分组",
  notify: "通知设置",
  runs: "运行记录",
};

const ALIAS_TITLES: Record<string, string> = {};

function normalize(path: string): string {
  return path.length > 1 ? path.replace(/\/+$/, "") : path;
}

/** 优先使用权限菜单真实名称；隐藏页与详情子路径使用本地注册表名称。 */
export function titleOfPath(pathname: string, menus: AdmMenuVo[] = []): string {
  const path = normalize(pathname || "/");
  if (path === "/") {
    const root = menus.find((menu) => menu.path === "/" && menu.linkType === 1 && menu.enabled !== false);
    if (root?.name) return root.name;
  }
  if (STATIC_TITLES[path]) return STATIC_TITLES[path];
  let best: AdmMenuVo | undefined;
  let bestLength = -1;
  for (const menu of menus) {
    if (menu.linkType !== 1 || menu.enabled === false) continue;
    const candidate = normalize(menu.path || "");
    if (!candidate || candidate === "/") continue;
    if ((path === candidate || path.startsWith(`${candidate}/`)) && candidate.length > bestLength) {
      best = menu;
      bestLength = candidate.length;
    }
  }
  if (best?.name) return best.name;
  const slug = path.split("/").filter(Boolean).pop() ?? "";
  if (ALIAS_TITLES[slug]) return ALIAS_TITLES[slug];
  if (PAGE_COMPONENTS[slug]) return LOCAL_TITLES[slug] ?? slug;
  return "网络拨测中心";
}
