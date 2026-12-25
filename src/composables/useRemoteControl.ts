import { ref, type Ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { AccountRecord, TotpResult } from "../types/vault";
import { getDisplayTitle, getPrimaryIdentifier } from "../utils/accountHelpers";
import { useToast } from "./useToast";
import { useConfirm } from "./useConfirm";

export interface LanSyncStatus {
  enabled: boolean;
  running: boolean;
  host: string;
  port: number;
  secret_hex: string;
  device_name: string;
  pairing_uri: string;
}

export interface LanPeerConfig {
  host: string;
  port: number;
  secret_hex: string;
  device_name: string;
}

export function useRemoteControl(
  isUnlocked: Ref<boolean>,
  totpMap: Ref<Record<string, TotpResult>>,
  onRemoteLocked: (reasonMsg: string) => void
) {
  const { notify } = useToast();
  const { askConfirm } = useConfirm();

  const lanStatus = ref<LanSyncStatus>({
    enabled: false,
    running: false,
    host: "",
    port: 47292,
    secret_hex: "",
    device_name: "",
    pairing_uri: ""
  });
  const lanPeer = ref<LanPeerConfig | null>(null);
  const isSendingRemoteLock = ref(false);
  const isSendingLanAction = ref(false);

  async function refreshLanState() {
    try {
      lanStatus.value = await invoke<LanSyncStatus>("get_lan_sync_status");
    } catch (_) {}
    try {
      lanPeer.value = await invoke<LanPeerConfig | null>("get_lan_peer");
    } catch (_) {}
  }

  async function toggleLanSync() {
    try {
      const next = !lanStatus.value.enabled;
      lanStatus.value = await invoke<LanSyncStatus>("set_lan_sync_enabled", { enabled: next });
      notify(
        lanStatus.value.enabled
          ? `局域网协同已开启 (${lanStatus.value.host}:${lanStatus.value.port})，所有指令均经 AES-256-GCM 加密`
          : "局域网协同服务已关闭",
        "info",
        3000
      );
    } catch (err: any) {
      notify("切换局域网协同失败: " + err, "error");
    }
  }

  async function regenerateLanSecret() {
    const ok = await askConfirm({
      title: "重置局域网配对密钥",
      message: "重置后，之前已配对的手机/其他设备需要重新扫码或粘贴新配对码才能连接。确定继续吗？",
      type: "warning",
      confirmText: "立即重置",
      cancelText: "取消"
    });
    if (!ok) return;
    try {
      lanStatus.value = await invoke<LanSyncStatus>("regenerate_lan_sync_secret");
      notify("局域网配对密钥已重置，请重新配对设备", "success");
    } catch (err: any) {
      notify("重置密钥失败: " + err, "error");
    }
  }

  async function copyLanPairingUri() {
    if (!lanStatus.value.pairing_uri) return;
    await navigator.clipboard.writeText(lanStatus.value.pairing_uri);
    notify("已复制局域网配对码（请粘贴到手机端「设置 → 跨设备协同」中）", "success", 3200);
  }

  async function pairLanPeer(uri: string) {
    const trimmed = (uri || "").trim();
    if (!trimmed) {
      notify("请先粘贴电脑端生成的 avlan://pair?... 配对码", "warning");
      return false;
    }
    try {
      lanPeer.value = await invoke<LanPeerConfig>("pair_lan_peer", { uri: trimmed });
      const res = await invoke<{ ok: boolean; message: string }>("send_lan_action", {
        action: "ping"
      });
      notify(res.ok ? `配对成功！${res.message}` : `已保存配对信息，但连接测试未通过: ${res.message}`, res.ok ? "success" : "warning", 3500);
      return true;
    } catch (err: any) {
      notify("配对失败: " + err, "error");
      return false;
    }
  }

  async function clearLanPeer() {
    try {
      await invoke("clear_lan_peer");
      lanPeer.value = null;
      notify("已解除局域网设备配对", "info");
    } catch (err: any) {
      notify("解除配对失败: " + err, "error");
    }
  }

  async function sendLanAction(
    action: "ping" | "remote_unlock" | "remote_lock" | "trigger_sync" | "push_credential",
    record?: AccountRecord
  ) {
    if (isSendingLanAction.value) return;
    isSendingLanAction.value = true;
    try {
      const payload: Record<string, any> = { action };
      if (action === "push_credential" && record) {
        payload.title = getDisplayTitle(record);
        payload.account = getPrimaryIdentifier(record);
        payload.password = record.password || "";
        payload.totpCode = totpMap.value[record.id]?.code || "";
      }
      const res = await invoke<{ ok: boolean; message: string }>("send_lan_action", payload);
      notify(res.message, res.ok ? "success" : "error", 3000);
    } catch (err: any) {
      notify("局域网指令发送失败: " + err, "error");
    } finally {
      isSendingLanAction.value = false;
    }
  }

  async function triggerRemoteLockAll() {
    const ok = await askConfirm({
      title: "远程锁定所有设备并吊销扩展会话",
      message: "将通过加密的 WebDAV 控制信封通知所有其他桌面端、手机端与浏览器扩展立即锁屏并清除持久化解锁状态。确定执行吗？",
      type: "danger",
      confirmText: "立即远程锁定",
      cancelText: "取消"
    });
    if (!ok) return;
    isSendingRemoteLock.value = true;
    try {
      const res = await invoke<{ lock_epoch: number }>("trigger_remote_lock_all", {
        reason: "用户主动发起远程全设备锁定"
      });
      notify(`已发布远程锁定指令（版本 #${res.lock_epoch}），其他设备与浏览器扩展将在同步时立即锁定`, "success", 4500);
    } catch (err: any) {
      notify("发起远程锁定失败: " + err, "error");
    } finally {
      isSendingRemoteLock.value = false;
    }
  }

  async function pollRemoteLockStatus() {
    if (!isUnlocked.value) return;
    try {
      const res = await invoke<{
        should_lock: boolean;
        locked_by: string;
        reason: string;
      }>("check_remote_lock_status");
      if (res.should_lock) {
        const who = res.locked_by ? `由 ${res.locked_by} 发起` : "收到云端远程锁定指令";
        onRemoteLocked(`保险库已远程锁定（${who}）`);
      }
    } catch (_) {}
  }

  return {
    lanStatus,
    lanPeer,
    isSendingRemoteLock,
    isSendingLanAction,
    refreshLanState,
    toggleLanSync,
    regenerateLanSecret,
    copyLanPairingUri,
    pairLanPeer,
    clearLanPeer,
    sendLanAction,
    triggerRemoteLockAll,
    pollRemoteLockStatus
  };
}
