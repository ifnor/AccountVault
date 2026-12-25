<script setup lang="ts">
import { ref, computed } from "vue";
import { ShieldAlert, ShieldCheck, X, Edit3, AlertTriangle, Copy, Clock, Calendar } from "lucide-vue-next";
import type { AccountRecord } from "../types/vault";
import type { PasswordHealthReport } from "../utils/passwordHealth";
import { getDisplayTitle, getPrimaryIdentifier } from "../utils/accountHelpers";

const props = defineProps<{
  visible: boolean;
  report: PasswordHealthReport;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "edit-record", record: AccountRecord): void;
}>();

const activeTab = ref<"reused" | "weak" | "old" | "expiring">("reused");

const currentItems = computed(() => {
  if (activeTab.value === "reused") return props.report.reused;
  if (activeTab.value === "weak") return props.report.weak;
  if (activeTab.value === "old") return props.report.old;
  return props.report.expiring;
});

const scoreColor = computed(() => {
  if (props.report.score >= 85) return "text-emerald-600";
  if (props.report.score >= 60) return "text-amber-600";
  return "text-rose-600";
});

const scoreBarColor = computed(() => {
  if (props.report.score >= 85) return "bg-emerald-500";
  if (props.report.score >= 60) return "bg-amber-500";
  return "bg-rose-500";
});
</script>

<template>
  <div v-if="visible" class="fixed inset-0 bg-black/45 backdrop-blur-sm z-50 flex items-center justify-center p-3 sm:p-4">
    <div class="w-full max-w-2xl bg-white rounded-3xl shadow-2xl border border-[#dadce0] flex flex-col max-h-[88vh] overflow-hidden">
      <div class="px-5 py-4 border-b border-[#f1f3f4] flex items-center justify-between bg-[#f8fafd]">
        <div class="flex items-center gap-2.5">
          <div class="w-9 h-9 rounded-xl bg-amber-50 text-amber-600 flex items-center justify-center">
            <ShieldCheck v-if="report.score >= 85" class="w-5 h-5 text-emerald-600" />
            <ShieldAlert v-else class="w-5 h-5" />
          </div>
          <div>
            <h2 class="text-sm font-bold text-[#202124]">密码安全体检中心</h2>
            <p class="text-[11px] text-[#5f6368]">全部检测均在本地离线完成，不向任何外部服务器发送数据</p>
          </div>
        </div>
        <button @click="emit('close')" class="p-1.5 hover:bg-[#e8eaed] rounded-full text-[#5f6368] cursor-pointer">
          <X class="w-4 h-4" />
        </button>
      </div>

      <!-- Score Banner -->
      <div class="px-5 py-4 bg-white border-b border-[#f1f3f4]">
        <div class="flex items-center justify-between gap-4 mb-2">
          <div>
            <div class="text-xs text-[#5f6368]">综合安全评分（已扫描 {{ report.totalWithPassword }} 个含密码账号）</div>
            <div class="text-[11px] text-[#80868b] mt-0.5">
              {{ report.totalIssues === 0 ? '非常棒！未发现明显密码安全隐患。' : `发现 ${report.totalIssues} 项可优化项，建议优先处理重复密码与弱密码。` }}
            </div>
          </div>
          <div class="text-right flex-shrink-0">
            <span :class="['text-3xl font-black font-mono', scoreColor]">{{ report.score }}</span>
            <span class="text-xs text-[#80868b]"> / 100</span>
          </div>
        </div>
        <div class="w-full h-2 bg-slate-100 rounded-full overflow-hidden">
          <div :class="['h-full transition-all duration-300', scoreBarColor]" :style="{ width: report.score + '%' }"></div>
        </div>
      </div>

      <!-- Category Tabs -->
      <div class="grid grid-cols-4 gap-2 px-5 py-3 bg-[#f8fafd] border-b border-[#f1f3f4]">
        <button
          type="button"
          @click="activeTab = 'reused'"
          :class="['p-2.5 rounded-2xl border text-left transition cursor-pointer', activeTab === 'reused' ? 'bg-white border-[#1a73e8] shadow-2xs' : 'bg-white/60 border-[#dadce0]/70 hover:bg-white']"
        >
          <div class="flex items-center justify-between text-[11px] text-[#5f6368]">
            <span>重复密码</span>
            <Copy class="w-3.5 h-3.5 text-rose-500" />
          </div>
          <div class="text-lg font-bold font-mono text-[#202124] mt-0.5">{{ report.reused.length }}</div>
        </button>

        <button
          type="button"
          @click="activeTab = 'weak'"
          :class="['p-2.5 rounded-2xl border text-left transition cursor-pointer', activeTab === 'weak' ? 'bg-white border-[#1a73e8] shadow-2xs' : 'bg-white/60 border-[#dadce0]/70 hover:bg-white']"
        >
          <div class="flex items-center justify-between text-[11px] text-[#5f6368]">
            <span>弱密码</span>
            <AlertTriangle class="w-3.5 h-3.5 text-amber-500" />
          </div>
          <div class="text-lg font-bold font-mono text-[#202124] mt-0.5">{{ report.weak.length }}</div>
        </button>

        <button
          type="button"
          @click="activeTab = 'old'"
          :class="['p-2.5 rounded-2xl border text-left transition cursor-pointer', activeTab === 'old' ? 'bg-white border-[#1a73e8] shadow-2xs' : 'bg-white/60 border-[#dadce0]/70 hover:bg-white']"
        >
          <div class="flex items-center justify-between text-[11px] text-[#5f6368]">
            <span>长期未换</span>
            <Clock class="w-3.5 h-3.5 text-indigo-500" />
          </div>
          <div class="text-lg font-bold font-mono text-[#202124] mt-0.5">{{ report.old.length }}</div>
        </button>

        <button
          type="button"
          @click="activeTab = 'expiring'"
          :class="['p-2.5 rounded-2xl border text-left transition cursor-pointer', activeTab === 'expiring' ? 'bg-white border-[#1a73e8] shadow-2xs' : 'bg-white/60 border-[#dadce0]/70 hover:bg-white']"
        >
          <div class="flex items-center justify-between text-[11px] text-[#5f6368]">
            <span>即将到期</span>
            <Calendar class="w-3.5 h-3.5 text-orange-500" />
          </div>
          <div class="text-lg font-bold font-mono text-[#202124] mt-0.5">{{ report.expiring.length }}</div>
        </button>
      </div>

      <!-- Issue List -->
      <div class="flex-1 overflow-y-auto p-4 space-y-2">
        <div v-if="currentItems.length === 0" class="py-12 text-center text-xs text-emerald-700">
          ✅ 当前分类下未发现任何安全隐患
        </div>
        <div
          v-else
          v-for="(item, idx) in currentItems"
          :key="item.record.id + '_' + idx"
          class="p-3 bg-[#f8fafd] rounded-2xl border border-[#dadce0]/80 flex items-center justify-between gap-3"
        >
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-2">
              <span class="text-xs font-bold text-[#202124] truncate">{{ getDisplayTitle(item.record) }}</span>
              <span
                :class="[
                  'text-[10px] px-1.5 py-0.5 rounded-full font-semibold flex-shrink-0',
                  item.severity === 'high' ? 'bg-rose-100 text-rose-700' : item.severity === 'medium' ? 'bg-amber-100 text-amber-800' : 'bg-slate-200 text-slate-700'
                ]"
              >
                {{ item.severity === 'high' ? '高危' : item.severity === 'medium' ? '中危' : '提示' }}
              </span>
            </div>
            <div class="text-[11px] text-[#5f6368] truncate">{{ getPrimaryIdentifier(item.record) }}</div>
            <div class="text-[11px] text-rose-600/90 mt-0.5">{{ item.reason }}</div>
          </div>
          <button
            type="button"
            @click="emit('edit-record', item.record)"
            class="px-3 py-1.5 bg-[#1a73e8] hover:bg-[#1557b0] text-white rounded-xl text-[11px] font-semibold flex items-center gap-1 flex-shrink-0 cursor-pointer"
          >
            <Edit3 class="w-3 h-3" />
            <span>立即修复</span>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
