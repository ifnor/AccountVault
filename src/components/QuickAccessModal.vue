<script setup lang="ts">
import { ref, computed, watch, nextTick } from "vue";
import { Search, KeyRound, Copy, Clock, User, X } from "lucide-vue-next";
import type { AccountRecord, TotpResult } from "../types/vault";
import { getDisplayTitle, getPrimaryIdentifier } from "../utils/accountHelpers";

const props = defineProps<{
  visible: boolean;
  records: AccountRecord[];
  totpMap: Record<string, TotpResult>;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "copy", text: string, key: string, toastMsg: string): void;
  (e: "select", id: string): void;
}>();

const query = ref("");
const activeIdx = ref(0);
const inputRef = ref<HTMLInputElement | null>(null);

const results = computed(() => {
  const q = query.value.trim().toLowerCase();
  const list = props.records.filter((r) => !r.deleted_at);
  if (!q) return list.slice(0, 12);
  return list
    .filter((r) => {
      return (
        (r.title || "").toLowerCase().includes(q) ||
        (r.username || "").toLowerCase().includes(q) ||
        (r.email || "").toLowerCase().includes(q) ||
        (r.login_url || "").toLowerCase().includes(q) ||
        (r.group || "").toLowerCase().includes(q)
      );
    })
    .slice(0, 15);
});

watch(
  () => props.visible,
  async (v) => {
    if (v) {
      query.value = "";
      activeIdx.value = 0;
      await nextTick();
      inputRef.value?.focus();
    }
  }
);

watch(results, () => {
  activeIdx.value = 0;
});

function copyPassword(r: AccountRecord) {
  if (!r.password) return;
  emit("copy", r.password, "qa_pwd_" + r.id, `已复制 [${getDisplayTitle(r)}] 的密码`);
  emit("close");
}

function copyAccount(r: AccountRecord) {
  const acc = getPrimaryIdentifier(r);
  if (!acc) return;
  emit("copy", acc, "qa_acc_" + r.id, `已复制 [${getDisplayTitle(r)}] 的账号`);
  emit("close");
}

function copyTotp(r: AccountRecord) {
  const code = props.totpMap[r.id]?.code;
  if (!code) return;
  emit("copy", code, "qa_totp_" + r.id, `已复制 [${getDisplayTitle(r)}] 的 2FA 验证码`);
  emit("close");
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.preventDefault();
    emit("close");
    return;
  }
  if (e.key === "ArrowDown") {
    e.preventDefault();
    if (results.value.length > 0) {
      activeIdx.value = (activeIdx.value + 1) % results.value.length;
    }
    return;
  }
  if (e.key === "ArrowUp") {
    e.preventDefault();
    if (results.value.length > 0) {
      activeIdx.value = (activeIdx.value - 1 + results.value.length) % results.value.length;
    }
    return;
  }
  const current = results.value[activeIdx.value];
  if (!current) return;

  if (e.key === "Enter") {
    e.preventDefault();
    if (current.password) {
      copyPassword(current);
    } else if (props.totpMap[current.id]?.code) {
      copyTotp(current);
    } else {
      emit("select", current.id);
      emit("close");
    }
  } else if (e.ctrlKey && e.key.toLowerCase() === "u") {
    e.preventDefault();
    copyAccount(current);
  } else if (e.ctrlKey && e.key.toLowerCase() === "t") {
    e.preventDefault();
    copyTotp(current);
  }
}
</script>

<template>
  <div
    v-if="visible"
    class="fixed inset-0 bg-black/45 backdrop-blur-xs z-[60] flex items-start justify-center pt-[12vh] px-3"
    @click.self="emit('close')"
  >
    <div
      class="w-full max-w-xl bg-white rounded-2xl shadow-2xl border border-[#dadce0] overflow-hidden"
      @keydown="handleKeydown"
    >
      <div class="px-4 py-3 border-b border-[#f1f3f4] flex items-center gap-2.5 bg-[#f8fafd]">
        <Search class="w-4 h-4 text-[#1a73e8] flex-shrink-0" />
        <input
          ref="inputRef"
          v-model="query"
          type="text"
          placeholder="快速检索平台、账号、邮箱或网址...（Enter 复制密码 · Ctrl+U 账号 · Ctrl+T 2FA）"
          class="flex-1 bg-transparent text-sm text-[#202124] outline-none placeholder:text-[#80868b]"
        />
        <button @click="emit('close')" class="p-1 hover:bg-[#e8eaed] rounded-full text-[#5f6368] cursor-pointer">
          <X class="w-4 h-4" />
        </button>
      </div>

      <div class="max-h-[52vh] overflow-y-auto p-2 space-y-1">
        <div v-if="results.length === 0" class="py-10 text-center text-xs text-[#80868b]">
          未找到匹配的账号记录
        </div>
        <div
          v-else
          v-for="(r, idx) in results"
          :key="r.id"
          @mouseenter="activeIdx = idx"
          @click="emit('select', r.id); emit('close')"
          :class="[
            'px-3 py-2.5 rounded-xl flex items-center justify-between gap-2 cursor-pointer transition',
            idx === activeIdx ? 'bg-[#e8f0fe]' : 'hover:bg-[#f8fafd]'
          ]"
        >
          <div class="min-w-0 flex-1">
            <div class="text-xs font-bold text-[#202124] truncate">{{ getDisplayTitle(r) }}</div>
            <div class="text-[11px] text-[#5f6368] truncate">{{ getPrimaryIdentifier(r) || r.login_url || '无账号标识' }}</div>
          </div>
          <div class="flex items-center gap-1 flex-shrink-0" @click.stop>
            <button
              v-if="getPrimaryIdentifier(r)"
              type="button"
              @click="copyAccount(r)"
              class="px-2 py-1 bg-white hover:bg-slate-100 text-[#3c4043] border border-[#dadce0] rounded-lg text-[10px] font-medium flex items-center gap-1 cursor-pointer"
              title="复制账号 (Ctrl+U)"
            >
              <User class="w-3 h-3" />
              <span>账号</span>
            </button>
            <button
              v-if="r.password"
              type="button"
              @click="copyPassword(r)"
              class="px-2 py-1 bg-[#1a73e8] hover:bg-[#1557b0] text-white rounded-lg text-[10px] font-medium flex items-center gap-1 cursor-pointer"
              title="复制密码 (Enter)"
            >
              <KeyRound class="w-3 h-3" />
              <span>密码</span>
            </button>
            <button
              v-if="totpMap[r.id]?.code"
              type="button"
              @click="copyTotp(r)"
              class="px-2 py-1 bg-emerald-600 hover:bg-emerald-700 text-white rounded-lg text-[10px] font-mono font-semibold flex items-center gap-1 cursor-pointer"
              title="复制 2FA 验证码 (Ctrl+T)"
            >
              <Clock class="w-3 h-3" />
              <span>{{ totpMap[r.id].code }}</span>
            </button>
            <button
              v-else-if="!r.password"
              type="button"
              @click="emit('select', r.id); emit('close')"
              class="px-2 py-1 bg-white border border-[#dadce0] rounded-lg text-[10px] text-[#5f6368] flex items-center gap-1 cursor-pointer"
            >
              <Copy class="w-3 h-3" />
              <span>查看</span>
            </button>
          </div>
        </div>
      </div>

      <div class="px-4 py-2 bg-[#f8fafd] border-t border-[#f1f3f4] flex items-center justify-between text-[10px] text-[#80868b]">
        <span>快捷键：全局 <kbd class="px-1 py-0.5 bg-white border border-[#dadce0] rounded">Ctrl+Shift+Space</kbd> · 应用内 <kbd class="px-1 py-0.5 bg-white border border-[#dadce0] rounded">Ctrl+K</kbd></span>
        <span>Esc 关闭</span>
      </div>
    </div>
  </div>
</template>
