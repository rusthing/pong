import type { ReactNode } from "react";
import { Button as KitButton } from "@/components/ui/primitives";

/** 兼容迁移期的 type/danger/size 调用，最终仍渲染统一 kit Button。 */
export function Button({
  type,
  danger,
  size,
  icon,
  loading,
  children,
  variant,
  block,
  ghost: _ghost,
  className,
  ...props
}: Omit<React.ComponentProps<typeof KitButton>, "size" | "type"> & {
  type?: "primary" | "default" | "link" | "text" | "dashed" | "reset" | "submit" | "button";
  danger?: boolean;
  size?: "small" | "middle" | "large" | "xs" | "sm" | "md";
  icon?: ReactNode;
  block?: boolean;
  ghost?: boolean;
}) {
  const resolvedVariant =
    variant ??
    (danger
      ? "danger"
      : type === "primary"
        ? "primary"
        : type === "link" || type === "text"
          ? "ghost"
          : "secondary");
  const htmlType = type === "submit" || type === "reset" || type === "button" ? type : "button";
  return (
    <KitButton
      {...props}
      type={htmlType}
      variant={resolvedVariant}
      className={block ? "w-full" : className}
      size={size === "small" || size === "xs" ? "xs" : size === "large" || size === "md" ? "md" : "sm"}
      icon={icon}
      loading={loading}
    >
      {children}
    </KitButton>
  );
}

export default Button;
