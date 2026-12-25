export interface EmergencyKitParams {
  appVersion: string;
  accountCount: number;
  webdavUrl: string;
  webdavUser: string;
}

function escapeHtml(raw: string): string {
  return String(raw || "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

export function generateEmergencyKitHtml(params: EmergencyKitParams): string {
  const createdAt = new Date().toLocaleString("zh-CN", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit"
  });

  return `<!DOCTYPE html>
<html lang="zh-CN">
<head>
  <meta charset="UTF-8" />
  <title>AccountVault 应急恢复卡</title>
  <style>
    * { box-sizing: border-box; }
    body {
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "Microsoft YaHei UI", sans-serif;
      color: #0f172a;
      background: #f8fafc;
      margin: 0;
      padding: 28px;
    }
    .sheet {
      max-width: 720px;
      margin: 0 auto;
      background: #ffffff;
      border: 2px solid #1e293b;
      border-radius: 14px;
      padding: 28px 32px;
    }
    .header {
      display: flex;
      justify-content: space-between;
      align-items: center;
      border-bottom: 2px solid #e2e8f0;
      padding-bottom: 14px;
      margin-bottom: 18px;
    }
    .title { font-size: 22px; font-weight: 800; color: #1d4ed8; }
    .subtitle { font-size: 12px; color: #64748b; margin-top: 4px; }
    .badge {
      font-size: 11px;
      font-weight: 700;
      color: #b91c1c;
      background: #fef2f2;
      border: 1px solid #fecaca;
      padding: 5px 10px;
      border-radius: 999px;
    }
    .grid {
      display: grid;
      grid-template-columns: 1fr 1fr;
      gap: 12px;
      margin-bottom: 18px;
    }
    .field {
      border: 1px solid #cbd5e1;
      border-radius: 10px;
      padding: 10px 12px;
      background: #f8fafc;
    }
    .field.full { grid-column: 1 / -1; }
    .label { font-size: 11px; font-weight: 700; color: #475569; margin-bottom: 4px; }
    .value { font-family: Consolas, monospace; font-size: 13px; color: #0f172a; word-break: break-all; }
    .write-box {
      border: 2px dashed #94a3b8;
      border-radius: 10px;
      padding: 16px;
      margin-bottom: 18px;
      background: #fffbeb;
    }
    .write-line {
      height: 30px;
      border-bottom: 1px solid #cbd5e1;
      margin-top: 8px;
    }
    .steps {
      font-size: 12.5px;
      line-height: 1.7;
      color: #334155;
      padding-left: 18px;
    }
    .footer {
      margin-top: 18px;
      padding-top: 12px;
      border-top: 1px solid #e2e8f0;
      font-size: 11px;
      color: #64748b;
      display: flex;
      justify-content: space-between;
    }
    @media print {
      body { background: #ffffff; padding: 0; }
      .sheet { border: 1.5px solid #000; box-shadow: none; }
    }
  </style>
</head>
<body>
  <div class="sheet">
    <div class="header">
      <div>
        <div class="title">AccountVault 应急恢复卡</div>
        <div class="subtitle">零知识加密保险库 · 请打印后离线妥善保管（切勿上传至公开网盘）</div>
      </div>
      <div class="badge">机密 · 仅离线保存</div>
    </div>

    <div class="grid">
      <div class="field">
        <div class="label">生成时间</div>
        <div class="value">${escapeHtml(createdAt)}</div>
      </div>
      <div class="field">
        <div class="label">软件版本 / 账号总数</div>
        <div class="value">v${escapeHtml(params.appVersion)} · ${params.accountCount} 条记录</div>
      </div>
      <div class="field full">
        <div class="label">WebDAV 云端同步目录地址</div>
        <div class="value">${escapeHtml(params.webdavUrl || "（尚未配置 WebDAV）")}</div>
      </div>
      <div class="field full">
        <div class="label">WebDAV 同步账号（应用密码请手写或另行保管）</div>
        <div class="value">${escapeHtml(params.webdavUser || "（尚未配置）")}</div>
      </div>
    </div>

    <div class="write-box">
      <div class="label">主密码手写留存区（出于安全考虑，系统绝不自动打印明文主密码，建议打印后手写并锁入保险箱）：</div>
      <div class="write-line"></div>
      <div class="label" style="margin-top:12px;">WebDAV 应用密码 / 主密码提示词（可选）：</div>
      <div class="write-line"></div>
    </div>

    <div class="label">灾难恢复步骤：</div>
    <ol class="steps">
      <li>在新设备安装 AccountVault（桌面端、Android 端或浏览器扩展）。</li>
      <li>如有本地 <code>.avault</code> 密文备份文件，可在「设置 → 备份与导出」中导入并用主密码解密。</li>
      <li>如已启用 WebDAV 云端同步，填写上方 WebDAV 地址、账号及应用密码，点击「从云端拉取」并输入主密码即可完整恢复全部账号、2FA 密钥与 Passkey。</li>
    </ol>

    <div class="footer">
      <span>AccountVault Open Source Password Manager</span>
      <span>打印快捷键：Ctrl + P / Cmd + P</span>
    </div>
  </div>
</body>
</html>`;
}
