import type { PongGroupTreeVo } from '@/api/types';

export interface FlatGroup {
  node: PongGroupTreeVo;
  depth: number;
}

export function flattenGroups(nodes: PongGroupTreeVo[], depth = 0): FlatGroup[] {
  return nodes.flatMap((node) => [
    { node, depth },
    ...flattenGroups(node.children ?? [], depth + 1),
  ]);
}

export function groupLabel(node: PongGroupTreeVo, depth = 0): string {
  return `${'\u00a0\u00a0'.repeat(depth)}${depth ? '└ ' : ''}${node.name}`;
}

export function findGroup(nodes: PongGroupTreeVo[], id?: string | null): PongGroupTreeVo | null {
  if (!id) return null;
  for (const node of nodes) {
    if (String(node.id) === String(id)) return node;
    const hit = findGroup(node.children ?? [], id);
    if (hit) return hit;
  }
  return null;
}
