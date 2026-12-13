import { describe, expect, it } from "vitest";
import { titleOfPath } from "@/federation/title";
import { BUILTIN_MENUS } from "@/components/layout/builtin-menus";

describe("pong 联邦标题", () => {
  it("优先使用权限菜单真实名称并在 authz 返回后更新", () => {
    expect(titleOfPath("/targets", [])).toBe("拨测目标");
    const renamed = BUILTIN_MENUS.map((menu) =>
      menu.component === "targets" ? { ...menu, name: "巡检目标（租户定制）" } : menu,
    );
    expect(titleOfPath("/targets", renamed)).toBe("巡检目标（租户定制）");
    const rootRenamed = BUILTIN_MENUS.map((menu) =>
      menu.path === "/" ? { ...menu, name: "拨测总览（租户）" } : menu,
    );
    expect(titleOfPath("/", rootRenamed)).toBe("拨测总览（租户）");
  });

  it("覆盖全部菜单、详情子路径和个人中心", () => {
    expect(titleOfPath("/targets/123", BUILTIN_MENUS)).toBe("拨测目标");
    expect(titleOfPath("/groups", BUILTIN_MENUS)).toBe("目标分组");
    expect(titleOfPath("/notify", [])).toBe("通知设置");
    expect(titleOfPath("/runs", [])).toBe("运行记录");
    expect(titleOfPath("/profile", [])).toBe("个人中心");
    expect(titleOfPath("/unknown", [])).toBe("网络拨测中心");
  });
});
