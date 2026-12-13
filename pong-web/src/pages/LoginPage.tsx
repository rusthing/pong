import { useNavigate, useSearchParams } from "react-router-dom";
import { useAuth } from "@/auth/AuthContext";
import { ApiError } from "@/lib/http";
import { LoginShell } from "@/login/LoginShell";

const CODE_TEXT: Record<string, string> = {
  ADM00001: "账号或口令不正确，请重新输入。",
  ADM00002: "账号已被锁定，请稍后再试或让管理员处理。",
  ADM00003: "账号已停用。",
  ADM00004: "账号已过期。",
  ADM00005: "登录状态已失效，请重新登录。",
  ADM00006: "该登录标识命中多个账号，请改用登录名。",
};

export function LoginPage() {
  const { login } = useAuth();
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const rawReturn = params.get("returnUrl") ?? "/";
  const returnUrl =
    rawReturn.startsWith("/") &&
    !rawReturn.startsWith("//") &&
    !rawReturn.includes("\\") &&
    !/[\u0000-\u001f]/.test(rawReturn) &&
    rawReturn.split(/[?#]/)[0] !== "/login"
      ? rawReturn
      : "/";

  async function submit(account: string, password: string) {
    try {
      await login(account, password);
    } catch (reason) {
      if (reason instanceof ApiError) {
        throw new Error(reason.code ? CODE_TEXT[reason.code] ?? reason.message : reason.message);
      }
      throw reason instanceof Error ? reason : new Error("登录失败");
    }
    navigate(returnUrl, { replace: true });
  }

  // brands.tsx 由 kit 同步且尚无 pong 键；复用同为事件中心的 alarm 视觉，
  // 登录后的产品名由 AppShell/app.config 的 pong 品牌呈现。
  return <LoginShell brand="alarm" onSubmit={submit} />;
}
