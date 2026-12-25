<script setup lang="ts">
import { Trash2, RotateCcw, X, AlertTriangle } from "lucide-vue-next";
import type { AccountRecord } from "../types/vault";
import { getDisplayTitle, getPrimaryIdentifier } from "../utils/accountHelpers";

defineProps<{
  visible: boolean;
  items: AccountRecord[];
  loading: boolean;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "restore", id: string): void;
  (e: "purge", id: string): void;
  (e: "empty-trash"): void;
}>();

function formatDeletedTime(ts?: number | null) {
  if (!ts) return "未知时间";
  const ms = ts < 1e12 ? ts * 1000 : ts;
  const d = new Date(ms);
  return d.toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit"
  });
}
</script>

<template>
  <div v-if="visible" class="fixed inset-0 bg-black/45 backdrop-blur-sm z-50 flex items-center justify-center p-3 sm:p-4">
    <div class="w-full max-w-xl bg-white rounded-3xl shadow-2xl border border-[#dadce0] flex flex-col max-h-[85vh] overflow-hidden">
      <div class="px-5 py-4 border-b border-[#f1f3f4] flex items-center justify-between bg-[#f8fafd]">
        <div class="flex items-center gap-2.5">
          <div class="w-8 h-8 rounded-xl bg-rose-50 text-rose-600 flex items-center justify-center">
            <Trash2 class="w-4 h-4" />
          </div>
          <div>
            <h2 class="text-sm font-bold text-[#202124]">回收站 ({{ items.length }})</h2>
            <p class="text-[11px] text-[#5f6368]">已删除的账号可随时一键恢复，彻底删除后将无法找回</p>
          </div>
        </div>
        <button @click="emit('close')" class="p-1.5 hover:bg-[#e8eaed] rounded-full text-[#5f6368] cursor-pointer">
          <X class="w-4 h-4" />
        </button>
      </div>

      <div class="flex-1 overflow-y-auto p-4 space-y-2.5">
        <div v-if="loading" class="py-12 text-center text-xs text-[#80868b]">正在加载回收站...</div>
        <div v-else-if="items.length === 0" class="py-12 text-center space-y-2">
          <div class="w-12 h-12 rounded-2xl bg-slate-100 text-slate-400 flex items-center justify-center mx-auto">
            <Trash2 class="w-6 h-6" />
          </div>
          <div class="text-xs font-medium text-[#5f6368]">回收站为空</div>
          <div class="text-[11px] text-[#80868b]">删除的账号记录会先暂存在这里，防止误删。</div>
        </div>
        <div
          v-else
          v-for="item in items"
          :key="item.id"
          class="p-3 bg-[#f8fafd] rounded-2xl border border-[#dadce0]/80 flex items-center justify-between gap-3"
        >
          <div class="min-w-0 flex-1">
            <div class="text-xs font-bold text-[#202124] truncate">{{ getDisplayTitle(item) }}</div>
            <div class="text-[11px] text-[#5f6368] truncate">{{ getPrimaryIdentifier(item) || "无账号标识" }}</div>
            <div class="text-[10px] text-[#80868b] mt-0.5">删除于 {{ formatDeletedTime(item.deleted_at) }}</div>
          </div>
          <div class="flex items-center gap-1.5 flex-shrink-0">
            <button
              type="button"
              @click="emit('restore', item.id)"
              class="px-2.5 py-1.5 bg-[#e8f0fe] hover:bg-[#d2e3fc] text-[#1a73e8] rounded-xl text-[11px] font-semibold flex items-center gap-1 cursor-pointer"
            >
              <RotateCcw class="w-3 h-3" />
              <span>恢复</span>
            </button>
            <button
              type="button"
              @click="emit('purge', item.id)"
              class="px-2.5 py-1.5 bg-white hover:bg-rose-50 text-rose-600 border border-rose-200 rounded-xl text-[11px] font-medium cursor-pointer"
            >
              彻底删除
            </button>
          </div>
        </div>
      </div>

      <div v-if="items.length > 0" class="px-5 py-3 border-t border-[#f1f3f4] bg-[#f8fafd] flex items-center justify-between gap-2">
        <span class="text-[11px] text-amber-700 flex items-center gap-1">
          <AlertTriangle class="w-3.5 h-3.5 flex-shrink-0" />
          <span>清空后将从本地数据库永久移除</span>
        </span>
        <button
          type="button"
          @click="emit('empty-trash')"
          class="px-3.5 py-1.5 bg-rose-600 hover:bg-rose-700 text-white rounded-xl text-xs font-semibold cursor-pointer"
        >
          清空回收站
        </button>
      </div>
    </div>
  </div>
</template>
