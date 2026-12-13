import { Typography } from '@/components/ui/compat';

/** 把 JSON 文本格式化展示；解析失败按原文显示，绝不吞内容 */
export function JsonView({ text }: { text?: string | null }) {
  if (!text) return <Typography.Text type="secondary">—</Typography.Text>;
  let pretty = text;
  try {
    pretty = JSON.stringify(JSON.parse(text), null, 2);
  } catch {
    // 非 JSON 也照原样给出，排查时原文比「解析失败」有用
  }
  return (
    <pre className="pong-json-view" title={text}>
      {pretty}
    </pre>
  );
}
