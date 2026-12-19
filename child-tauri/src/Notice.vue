<script setup>
import { ref, onMounted, onUnmounted } from 'vue'
import { listen } from '@tauri-apps/api/event'

const notice = ref({
  title: '即将进入学习时间',
  body: '记得准备收尾，等会儿就能继续放松啦～',
})
let stop

onMounted(async () => {
  stop = await listen('notice', ({ payload }) => {
    if (payload?.title) notice.value = payload
  })
})
onUnmounted(() => stop?.())
</script>

<template>
  <div class="notice-shell" role="status" aria-live="polite">
    <img src="./book.svg" alt="" class="notice-logo" />
    <div class="notice-copy">
      <strong>{{ notice.title }}</strong>
      <span>{{ notice.body }}</span>
    </div>
  </div>
</template>

<style scoped>
.notice-shell {
  width: 100vw;
  height: 100vh;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 12px 16px;
  background: linear-gradient(135deg, #ffffff 0%, #eaf9f2 100%);
  border: 2px solid #18a489;
  color: #163b3b;
  overflow: hidden;
  user-select: none;
}
.notice-logo {
  width: 38px;
  height: 38px;
  flex: none;
}
.notice-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
.notice-copy strong {
  font-size: 15px;
  line-height: 1.3;
  color: #075b52;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.notice-copy span {
  font-size: 13px;
  line-height: 1.35;
  color: #466664;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
</style>
