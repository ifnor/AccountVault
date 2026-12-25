import type { AccountRecord } from "../types/vault";

export interface HealthIssueItem {
  record: AccountRecord;
  reason: string;
  severity: "high" | "medium" | "low";
}

export interface PasswordHealthReport {
  score: number;
  totalWithPassword: number;
  reused: HealthIssueItem[];
  weak: HealthIssueItem[];
  old: HealthIssueItem[];
  expiring: HealthIssueItem[];
  totalIssues: number;
}

const COMMON_WEAK_PATTERNS = new Set([
  "123456",
  "12345678",
  "123456789",
  "1234567890",
  "password",
  "qwerty",
  "qwerty123",
  "abc123",
  "admin",
  "admin123",
  "root",
  "111111",
  "000000",
  "88888888",
  "iloveyou",
  "letmein",
  "welcome",
  "passw0rd"
]);

export function evaluatePasswordWeakness(pwd: string): string | null {
  const p = pwd || "";
  if (!p) return null;
  if (COMMON_WEAK_PATTERNS.has(p.toLowerCase())) {
    return "属于高频常见弱口令，极易被字典爆破";
  }
  if (p.length < 8) {
    return `密码长度仅 ${p.length} 位（建议至少 12 位）`;
  }
  const classes =
    (/[a-z]/.test(p) ? 1 : 0) +
    (/[A-Z]/.test(p) ? 1 : 0) +
    (/\d/.test(p) ? 1 : 0) +
    (/[^a-zA-Z0-9]/.test(p) ? 1 : 0);
  if (/^\d+$/.test(p)) {
    return "纯数字密码，复杂度过低";
  }
  if (classes < 2 && p.length < 14) {
    return "字符类型过于单一（建议混合大小写、数字与符号）";
  }
  if (/^(.)\1+$/.test(p)) {
    return "全部为重复字符";
  }
  return null;
}

export function analyzePasswordHealth(
  records: AccountRecord[],
  nowMs: number = Date.now()
): PasswordHealthReport {
  const active = records.filter((r) => !r.deleted_at);
  const pwdGroups = new Map<string, AccountRecord[]>();
  const weak: HealthIssueItem[] = [];
  const old: HealthIssueItem[] = [];
  const expiring: HealthIssueItem[] = [];
  let totalWithPassword = 0;

  const OLD_DAYS_MS = 180 * 24 * 60 * 60 * 1000;
  const EXPIRE_WARN_DAYS = 30;

  for (const r of active) {
    const pwd = (r.password || "").trim();
    if (pwd) {
      totalWithPassword++;
      const list = pwdGroups.get(pwd) || [];
      list.push(r);
      pwdGroups.set(pwd, list);

      const weakReason = evaluatePasswordWeakness(pwd);
      if (weakReason) {
        weak.push({
          record: r,
          reason: weakReason,
          severity: pwd.length < 8 || COMMON_WEAK_PATTERNS.has(pwd.toLowerCase()) ? "high" : "medium"
        });
      }

      const rawTs = r.updated_at || r.created_at || 0;
      const tsMs = rawTs > 0 ? (rawTs < 1e12 ? rawTs * 1000 : rawTs) : 0;
      if (tsMs > 0 && nowMs - tsMs > OLD_DAYS_MS) {
        const days = Math.floor((nowMs - tsMs) / (24 * 60 * 60 * 1000));
        old.push({
          record: r,
          reason: `已连续 ${days} 天未更新密码`,
          severity: "low"
        });
      }
    }

    if (r.expire_at && /^\d{4}-\d{2}-\d{2}/.test(r.expire_at.trim())) {
      const expMs = new Date(r.expire_at.trim() + "T23:59:59").getTime();
      if (!Number.isNaN(expMs)) {
        const diffDays = Math.ceil((expMs - nowMs) / (24 * 60 * 60 * 1000));
        if (diffDays < 0) {
          expiring.push({
            record: r,
            reason: `已过期 ${Math.abs(diffDays)} 天 (${r.expire_at})`,
            severity: "high"
          });
        } else if (diffDays <= EXPIRE_WARN_DAYS) {
          expiring.push({
            record: r,
            reason: `${diffDays === 0 ? "今日" : `${diffDays} 天后`}到期 (${r.expire_at})`,
            severity: "medium"
          });
        }
      }
    }
  }

  const reused: HealthIssueItem[] = [];
  for (const [, group] of pwdGroups.entries()) {
    if (group.length >= 2) {
      for (const r of group) {
        reused.push({
          record: r,
          reason: `与另外 ${group.length - 1} 个账号共用同一密码（存在撞库风险）`,
          severity: "high"
        });
      }
    }
  }

  const totalIssues = reused.length + weak.length + old.length + expiring.length;
  let score = 100;
  if (totalWithPassword > 0) {
    const penalty =
      reused.length * 8 +
      weak.length * 10 +
      old.length * 2 +
      expiring.length * 3;
    score = Math.max(0, Math.min(100, Math.round(100 - Math.min(95, penalty))));
  }

  return {
    score,
    totalWithPassword,
    reused,
    weak,
    old,
    expiring,
    totalIssues
  };
}
