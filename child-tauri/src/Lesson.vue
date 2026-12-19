<script setup>
import { ref, nextTick, onMounted, onUnmounted, computed } from 'vue'
import {
  Lock,
  VideoCamera,
  Reading,
  Right,
  CircleCheckFilled,
  CaretRight,
  View,
  StarFilled,
  FullScreen,
  WarningFilled,
  Bell,
  RefreshLeft,
} from '@element-plus/icons-vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

const q = ref(null),
  typed = ref(''),
  field = ref(),
  pin = ref(''),
  emergency = ref(false)
const busy = ref(false),
  feedback = ref(''),
  ok = ref(true),
  error = ref(''),
  serial = ref(0),
  audioToast = ref('')
let audioToastTimer = null
const command = (action, value = null) => invoke('lesson', { action, value })

function playSuccessChime() {
  try {
    const AudioCtx = window.AudioContext || window.webkitAudioContext
    if (!AudioCtx) return
    const ctx = new AudioCtx()
    const notes = [523.25, 659.25, 783.99]
    const now = ctx.currentTime
    notes.forEach((freq, idx) => {
      const osc = ctx.createOscillator()
      const gain = ctx.createGain()
      osc.type = 'sine'
      osc.frequency.setValueAtTime(freq, now + idx * 0.11)
      gain.gain.setValueAtTime(0.001, now + idx * 0.11)
      gain.gain.exponentialRampToValueAtTime(0.18, now + idx * 0.11 + 0.025)
      gain.gain.exponentialRampToValueAtTime(0.001, now + idx * 0.11 + 0.34)
      osc.connect(gain)
      gain.connect(ctx.destination)
      osc.start(now + idx * 0.11)
      osc.stop(now + idx * 0.11 + 0.36)
    })
    setTimeout(() => ctx.close().catch(() => {}), 900)
  } catch {
    // ignore audio synthesis errors
  }
}
// 追加题目后进度分母以本轮新目标为准。
const progress = computed(() => Math.round((100 * q.value.done) / q.value.total))
const clock = (ms) =>
  [Math.floor((ms || 0) / 60000), Math.floor((ms || 0) / 1000) % 60]
    .map((n) => String(n).padStart(2, '0'))
    .join(':')
const remainingClock = (v) => clock(Math.max(0, (v?.duration || 0) - (v?.position || 0)))
const isAwayPaused = computed(
  () =>
    q.value?.mode === 'Video' &&
    q.value?.video &&
    !q.value.video.playing &&
    q.value.video.state === 'away' &&
    q.value.video.duration > 0 &&
    !emergency.value,
)
let stop
/** 每轮结束清空临时输入，视频事件只更新展示内容。 */
function render(next) {
  if (!next || !q.value) {
    typed.value = pin.value = feedback.value = error.value = ''
    emergency.value = false
  }
  // 长文与选项可独立滚动，换题时只重置答题区，保留阅读位置。
  if (next?.text !== q.value?.text) {
    document.querySelector('.questions')?.scrollTo(0, 0)
  }
  const prevMode = q.value?.mode
  const focus = next?.mode === 'Typing' && prevMode !== 'Typing'
  q.value = next
  if (next?.mode === 'Done' && prevMode !== 'Done') {
    playSuccessChime()
  }
  if (focus) nextTick(() => field.value?.focus())
}
/** 提交给 Rust 判定，避免前端直接写入进度或结束状态。 */
async function submit(action, value) {
  if (busy.value) return
  busy.value = true
  try {
    const result = await command(action, value)
    if (action === 'emergency') {
      emergency.value = value
      error.value = pin.value = ''
      if (!value) nextTick(() => field.value?.focus())
    } else if (!['rate', 'volume', 'fullscreen', 'rewind', 'reconnectAudio'].includes(action)) {
      render(result.question)
      typed.value = ''
      feedback.value = result.message
      ok.value = result.correct
      serial.value++
      nextTick(() => field.value?.focus())
    }
  } catch (e) {
    if (emergency.value) {
      error.value = String(e)
      pin.value = ''
    } else {
      ok.value = false
      feedback.value = String(e)
    }
  } finally {
    busy.value = false
  }
}
function answer() {
  if (typed.value.trim()) submit('answer', typed.value)
}
function changeVolume(val) {
  const num = Math.max(10, Math.min(100, Number(val) || 80))
  if (q.value?.video) q.value.video.volume = num
  command('volume', num).catch(() => {})
}
function toggleFullscreen() {
  if (!q.value?.video) return
  const next = !q.value.video.fullscreen
  q.value.video.fullscreen = next
  command('fullscreen', next).catch(() => {})
}
function rewindVideo() {
  if (!q.value?.video?.duration) return
  command('rewind', 10000).catch(() => {})
}
function reconnectAudio() {
  command('reconnectAudio').catch(() => {})
  audioToast.value = '已重连声音'
  clearTimeout(audioToastTimer)
  audioToastTimer = setTimeout(() => {
    audioToast.value = ''
  }, 1800)
}
function dismissDone() {
  command('dismissDone').catch(() => {})
}
function shortcut(event) {
  // 输入法候选、PIN 和长按键不能触发答题。
  if (!q.value || emergency.value || event.repeat || event.isComposing) return
  if (q.value.mode === 'Video' && q.value.video) {
    if (event.key === 'Escape' && q.value.video.fullscreen) {
      event.preventDefault()
      toggleFullscreen()
      return
    }
    if (event.key === 'f' || event.key === 'F') {
      event.preventDefault()
      toggleFullscreen()
      return
    }
    if (event.key === 'ArrowLeft') {
      event.preventDefault()
      rewindVideo()
      return
    }
  }
  if (q.value.mode === 'Choice') {
    if (q.value.reading && ['Enter', ' '].includes(event.key)) {
      event.preventDefault()
      submit('begin')
    } else if (!q.value.reading && /^[1-4a-d]$/i.test(event.key)) {
      submit('choose', 'abcd1234'.indexOf(event.key.toLowerCase()) % 4)
    }
  }
}
onMounted(async () => {
  stop = await listen('study', ({ payload }) => render(payload))
  render(await command('read'))
  window.addEventListener('keydown', shortcut)
})
onUnmounted(() => {
  stop?.()
  window.removeEventListener('keydown', shortcut)
})
</script>

<template>
  <div class="study" v-if="q" :class="{ cinema: q.mode === 'Video', 'cinema-full': q.mode === 'Video' && q.video?.fullscreen }">
    <section v-if="q.mode === 'Done'" class="done-card box" role="status" aria-live="polite">
      <div class="done-badge">
        <el-icon><StarFilled /></el-icon>
      </div>
      <h2>太棒啦！本轮学习任务已完成 🎉</h2>
      <p>认真学习的你真厉害！可以继续放松一会儿，记得保护眼睛哦～</p>
      <el-button type="primary" size="large" @click="dismissDone">立即返回</el-button>
    </section>
    <template v-else>
    <div v-if="q.mode !== 'Video'" class="studyhead row">
      <img src="./book.svg" alt="" />
      <b>学习端</b><span class="subject">{{ q.subject || '学习练习' }}</span>
      <div class="grow" />
      <div class="meter row">
        <el-icon><StarFilled /></el-icon>
        <el-progress :percentage="progress" :show-text="false" :stroke-width="10" />
        <b>{{ q.done }} <small>/ {{ q.total }}</small></b>
      </div>
    </div>
    <section v-if="q.mode === 'Typing'" class="practice box">
      <h2>{{ q.pinyin ? '写出高亮汉字的拼音' : '想一想，填出答案' }}</h2>
      <div v-if="q.pinyin" class="han">
        <div v-for="(char, i) in [...q.text]" :key="i" :class="{ current: i === q.index, done: i < q.index }">
          <small>{{ i === q.index && typed ? typed : q.sounds[i] }}</small
          >{{ char }}
          <el-icon v-if="i < q.index" class="solved"><CircleCheckFilled /></el-icon>
        </div>
      </div>
      <h1 v-else>{{ q.text }}</h1>
      <form class="row" @submit.prevent="answer">
        <input
          ref="field"
          v-model="typed"
          autofocus
          autocomplete="off"
          :maxlength="q.pinyin ? 6 : 60"
          :placeholder="q.pinyin ? '输入拼音' : '输入答案'"
          @keydown.space="q.pinyin && ($event.preventDefault(), answer())"
        />
        <el-button native-type="submit" type="primary" size="large" :disabled="!typed.trim() || busy"
          >提交答案<el-icon><Right /></el-icon></el-button
        >
      </form>
      <p class="feedback" aria-live="polite" :key="serial" :class="{ wrong: !ok }">
        <template v-if="feedback">{{ feedback }}</template>
        <span v-else>按 <kbd>Enter</kbd> 提交{{ q.pinyin ? '，ü 用 v 代替' : '' }}</span>
      </p>
    </section>
    <div v-else-if="q.mode === 'Choice'" class="choice">
      <article class="box">
        <div class="chapter row"><el-icon><Reading /></el-icon>阅读短文 <span>{{ q.article.number }} / {{ q.article.total }} 课</span></div>
        <h2>{{ q.article.title }}</h2>
        <p>{{ q.article.text }}</p>
      </article>
      <section class="box questions" :class="{ intro: q.reading }">
        <template v-if="q.reading">
          <div class="reading-art"></div>
          <h2>先读一读左侧短文</h2>
          <p>读完再答题。答题时可以随时回顾短文。</p>
          <el-button type="primary" size="large" :icon="CaretRight" @click="submit('begin')">读完了，开始答题</el-button></template
        >
        <template v-else>
          <div class="chapter row"><el-icon><View /></el-icon>选出正确答案</div>
          <h2>{{ q.text }}</h2>
          <button
            v-for="(option, i) in q.options"
            :key="option"
            class="option"
            :disabled="busy"
            @click="submit('choose', i)"
          >
            <b>{{ 'ABCD'[i] }}</b
            >{{ option }}
          </button>
          <div class="feedback" :key="serial" :class="{ wrong: !ok }">{{ feedback }}</div>
        </template>
        <p class="rule">错题稍后再练，每错 3 次加 1 题。<br v-if="q.wrong" />
          <span v-if="q.wrong">本轮答错 {{ q.wrong }} 次，已加 {{ q.added }} 题。</span>
        </p>
      </section>
    </div>
    <template v-else-if="q.video">
      <div v-if="!q.video.fullscreen" class="studyhead row">
        <span class="camera row" :class="{ seeing: q.video.playing }">
          <el-icon><VideoCamera /></el-icon>{{ q.video.message }}
        </span>
        <div class="grow" />
        <b class="film-title">{{ q.text }}</b>
      </div>
      <!-- 离开屏幕暂停时的醒目弹窗提示 -->
      <div v-if="isAwayPaused" class="away-modal" role="alertdialog" aria-live="assertive">
        <div class="away-card">
          <div class="away-badge">
            <el-icon><WarningFilled /></el-icon>
          </div>
          <h2>视频已暂停，请回到屏幕前！</h2>
          <p class="away-lead">检测到你离开了屏幕，所以视频自动暂停了哦。</p>
          <ul class="away-rules">
            <li><el-icon><VideoCamera /></el-icon>坐回摄像头前，<b>1 秒内会自动继续播放</b>（不用点按钮）</li>
            <li><el-icon><CircleCheckFilled /></el-icon>需要<b>完整看完本节视频</b>，才算完成本轮学习任务</li>
            <li><el-icon><Bell /></el-icon>当前已看 <b>{{ clock(q.video.position) }}</b> / {{ clock(q.video.duration) }}，还剩 <b>{{ remainingClock(q.video) }}</b></li>
          </ul>
          <p class="away-light-tip">小提示：如果正坐在屏幕前仍未恢复，请稍微调亮室内灯光或正对摄像头哦。</p>
        </div>
      </div>
      <div v-else-if="!q.video.playing" class="paused">
        <el-icon><VideoCamera /></el-icon>
        <h2>{{ q.video.message }}</h2>
        <p v-if="q.video.state === 'starting'">请面向屏幕坐好，马上开始播放（默认开启声音）。</p>
        <p v-else-if="q.video.duration">回到镜头前，视频会自动继续播放。</p>
      </div>
      <div class="transport row" :class="{ docked: q.video.fullscreen }">
        <button class="rewind-btn row" @click="rewindVideo" title="没听清？回听 10 秒 (←)">
          <el-icon><RefreshLeft /></el-icon>回听10秒
        </button>
        <span class="time-label">{{ clock(q.video.position) }} / {{ clock(q.video.duration) }}</span>
        <span v-if="q.video.duration" class="remain-pill">剩 {{ remainingClock(q.video) }}</span>
        <el-progress
          class="grow"
          :show-text="false"
          :percentage="q.video.duration ? Math.min(100, (100 * q.video.position) / q.video.duration) : 0"
        />
        <div class="volume-box row" title="调节视频音量；点击喇叭可重连耳机/扬声器声音">
          <button
            class="vol-reconnect"
            type="button"
            @click="reconnectAudio"
            title="拔插耳机无声？点此重连声音"
          >
            🔊{{ audioToast ? ' ' + audioToast : '' }}
          </button>
          <input
            class="vol-slider"
            type="range"
            min="10"
            max="100"
            step="5"
            :value="q.video.volume ?? 80"
            @input="changeVolume($event.target.value)"
          />
          <span class="vol-num">{{ q.video.volume ?? 80 }}%</span>
        </div>
        <div class="rate-group row">
          <button
            v-for="r in [100, 125, 150]"
            :key="r"
            :class="{ active: q.video.rate === r }"
            @click="submit('rate', r)"
          >
            {{ r / 100 }}×
          </button>
        </div>
        <button class="fs-btn row" @click="toggleFullscreen" :title="q.video.fullscreen ? '退出全屏 (Esc)' : '全屏观看 (F)'">
          <el-icon><FullScreen /></el-icon>{{ q.video.fullscreen ? '退出全屏' : '全屏' }}
        </button>
        <button v-if="q.video.fullscreen" class="rescue-inline row" @click="submit('emergency', true)">
          <el-icon><Lock /></el-icon>解锁
        </button>
      </div>
    </template>
    <div v-if="q.saveError" class="warning">保存失败，请家长检查磁盘空间</div>
    <button v-if="!(q.mode === 'Video' && q.video?.fullscreen)" class="rescue row" @click="submit('emergency', true)">
      <el-icon><Lock /></el-icon>家长紧急解锁
    </button>
    </template>
    <el-dialog
      :model-value="emergency"
      title="家长紧急解锁"
      width="390px"
      :show-close="false"
      :close-on-click-modal="false"
      :close-on-press-escape="false"
      destroy-on-close
    >
      <el-input
        v-model="pin"
        autofocus
        maxlength="12"
        type="password"
        placeholder="请输入家长 PIN"
        @keyup.enter="submit('unlock', pin)"
      />
      <p class="wrong">{{ error }}</p>
      <template #footer
        ><el-button @click="submit('emergency', false)">继续学习</el-button
        ><el-button type="primary" :loading="busy" @click="submit('unlock', pin)">结束本轮</el-button></template
      >
    </el-dialog>
  </div>
</template>
