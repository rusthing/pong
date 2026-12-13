import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { fieldMatchesNameList, useForm, type FormInstance } from "./form";

function captureForm(): FormInstance {
  let captured: FormInstance | undefined;
  function Capture() {
    const [form] = useForm();
    captured = form;
    return null;
  }
  renderToStaticMarkup(createElement(Capture));
  return captured!;
}

describe("Form.validateFields 路径选择", () => {
  it("父路径覆盖 Form.List 的所有子字段", () => {
    expect(fieldMatchesNameList(["rows", 0, "value"], ["rows"])).toBe(true);
    expect(fieldMatchesNameList(["rows", 1, "expression"], ["rows"])).toBe(true);
  });

  it("多个父路径取并集，其他字段不参与", () => {
    const wanted = ["name", "rows"];
    expect(fieldMatchesNameList("name", wanted)).toBe(true);
    expect(fieldMatchesNameList(["rows", 0, "target"], wanted)).toBe(true);
    expect(fieldMatchesNameList("remark", wanted)).toBe(false);
  });

  it("具体路径不会反向包含兄弟或父字段，未传列表时校验全部", () => {
    expect(fieldMatchesNameList(["rows", 0, "value"], [["rows", 0, "value"]])).toBe(true);
    expect(fieldMatchesNameList(["rows", 0, "target"], [["rows", 0, "value"]])).toBe(false);
    expect(fieldMatchesNameList("rows", [["rows", 0, "value"]])).toBe(false);
    expect(fieldMatchesNameList("remark")).toBe(true);
  });

  it("validateFields(['rows']) 实际执行已注册的子字段校验", async () => {
    const form = captureForm();
    const value = ["rows", 0, "value"];
    const target = ["rows", 0, "target"];
    form.setFieldValue("rows", [{ value: "", target: "" }]);
    form.register(value, [{ required: true, message: "值不能为空" }]);
    form.register(target, [{ required: true, message: "目标列不能为空" }]);

    const invalid = form.validateFields(["rows"]).catch((error) => error);
    await expect(invalid).resolves.toMatchObject({
      errorFields: [
        { name: value, errors: ["值不能为空"] },
        { name: target, errors: ["目标列不能为空"] },
      ],
    });

    form.setFieldValue(value, "select * from demo");
    form.setFieldValue(target, "name");
    await expect(form.validateFields(["rows"])).resolves.toBeTruthy();
  });
});
