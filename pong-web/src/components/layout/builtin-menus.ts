import type { AdmMenuContract } from "@/lib/adm-contract";

/** 仅 DEV 且 adm 不可用时使用；生产严格依赖 /adm/auth/me。 */
export const BUILTIN_MENUS: AdmMenuContract[] = [
  ["001", "overview", "概览", "/", "gauge"],
  ["002", "targets", "拨测目标", "/targets", "radio-tower"],
  ["003", "groups", "目标分组", "/groups", "folder-tree"],
  ["004", "runs", "运行记录", "/runs", "history"],
  ["005", "notify", "通知设置", "/notify", "bell"],
].map(([treeCode, code, name, path, icon]) => ({
  id: `builtin-${code}`,
  appId: "pong",
  treeCode,
  code,
  name,
  path,
  component: code,
  linkType: 1,
  icon,
  keepAlive: false,
  visible: true,
  enabled: true,
}));

/** 开发兜底只绕过前端界面门；pong/msg 后端与网关仍独立鉴权。 */
export const BUILTIN_PERM_URNS = [
  "GET:/pong/target",
  "GET:/pong/target/list",
  "GET:/pong/target/page",
  "GET:/pong/target/page-by-group",
  "GET:/pong/target/overview",
  "GET:/pong/target/runs",
  "GET:/pong/target/scan-config",
  "POST:/pong/target",
  "PUT:/pong/target",
  "DELETE:/pong/target/{id}",
  "POST:/pong/target/run",
  "POST:/pong/target/test",
  "POST:/pong/target/test-draft",
  "POST:/pong/target/enabled",
  "POST:/pong/target/silence",
  "GET:/pong/group",
  "GET:/pong/group/tree",
  "POST:/pong/group",
  "PUT:/pong/group",
  "DELETE:/pong/group/{id}",
  "GET:/msg/message/list",
  "GET:/msg/message-target/list",
  "GET:/msg/message-target-channel/list",
  "GET:/msg/target-category/list",
  "GET:/msg/target-category-channel/list",
  "GET:/msg/channel/list",
];
