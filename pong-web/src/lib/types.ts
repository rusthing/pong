import type { AdmMenuContract } from "@/lib/adm-contract";

/** 共享认证内核所需会话字段；pong 业务 DTO 继续由 api/types.ts 维护。 */
export interface AuthSession {
  token: string;
  tokenType: string;
  expireMs: string;
  userId: string;
  name: string;
  nickName?: string;
  accountAvatar?: string;
  loginPswdDefault: boolean;
  auditPswdSet: boolean;
  loginLogId: string;
}

export type AdmMenuVo = AdmMenuContract;
