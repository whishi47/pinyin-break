<template>
  <main class="home">
    <section class="sky">
      <header>
        <strong><img src="../assets/book.svg" alt="">学习休息站</strong>
        <nav><a href="#preview">学习体验</a><a href="#start">使用指南</a><a href="/download/setup">下载学习端</a></nav>
        <div class="actions">
          <router-link to="/login">{{ signedIn ? '进入家长端' : '登录' }}</router-link>
          <router-link v-if="!signedIn" class="white" to="/register">免费注册</router-link>
        </div>
      </header>
      <h1>游戏有节奏，<span>学习有进步</span></h1>
      <p>在手机上安排游戏时长和学习任务。<br class="phone">到时间，电脑自动切换到答题或视频课程。</p>
      <router-link class="white primary" to="/login">{{ signedIn ? '进入家长端' : '家长登录' }} <el-icon><Right /></el-icon></router-link>
      <div id="preview">
        <button v-for="item in previews" :key="item.name" :aria-pressed="selected.name === item.name"
          @click="selected = item">{{ item.name }}</button>
      </div>
      <figure>
        <img :key="selected.name" :src="selected.image" :alt="'学习端 · ' + selected.name" width="1440" height="900">
      </figure>
    </section>
    <p class="caption" aria-live="polite">{{ selected.description }}</p>
    <section id="start">
      <h2>怎样开始第一次学习？</h2>
      <div class="steps">
        <article v-for="step in steps" :key="step.name">
          <el-icon><component :is="step.icon"/></el-icon>
          <h3>{{ step.name }}</h3><p>{{ step.detail }}</p>
          <a v-if="step.download" href="/download/setup">下载 Windows 学习端 <el-icon><Download /></el-icon></a>
          <router-link v-else :to="step.path">{{ step.link }} <el-icon><Right /></el-icon></router-link>
        </article>
      </div>
    </section>
  </main>
</template>

<script setup>
import { computed, ref } from 'vue'
import { authState } from '../api'
import pinyin from '../assets/pinyin.webp'
import quiz from '../assets/quiz.webp'
import video from '../assets/video.webp'

const signedIn = computed(() => authState.authenticated)
const previews = [
  { name: '拼音练习', image: pinyin, description: '跟着高亮汉字输入拼音，逐字查看练习进度。' },
  { name: 'AI 启蒙', image: quiz, description: '先读短文，再做选择题。答错的题目会再次出现。' },
  { name: '视频学习', image: video, description: '开启摄像头检测后，离座自动暂停，回来接着看。' },
]
const selected = ref(previews[0])
const steps = [
  { name: '注册家长账号', icon: 'User', detail: '用手机注册，在套餐页兑换卡密，激活家庭控制台。', path: '/register', link: '注册或进入家长端' },
  { name: '连接学习电脑', icon: 'Monitor', detail: '在电脑安装学习端，设置家长 PIN，输入手机上生成的 8 位配对码。', download: true },
  { name: '安排学习任务', icon: 'Notebook', detail: '在电脑选择游戏，再用手机设置每轮时长、练习科目或视频章节。', path: '/dashboard', link: '打开家庭控制台' },
]
</script>

<style scoped>
.home { background: white; color: #162449; text-align: center; min-height: 100vh }
.sky { color:white; position: relative; isolation:isolate; padding: 0 5vw }
.sky::before { content:""; position:absolute; inset:0 0 24%; z-index:-1;
  background: radial-gradient(ellipse at 90% 100%, #25c4eb 0%,transparent 60%), linear-gradient(116deg,#6240ed,#3e67f1 52%,#368fea) }
header, strong, nav, .actions, a, #preview { display:flex; align-items:center }
header { max-width:1152px; margin:auto; padding:24px 0; gap:60px }
strong { gap:10px; font-size:21px; white-space:nowrap }
strong img { width:38px; border:2px solid white; border-radius:13px }
nav { gap:36px }
.actions { margin-left:auto; gap:12px }
a { text-decoration:none; color:inherit; font-weight:550; gap:8px; justify-content:center }
nav a:hover, article a:hover { text-decoration:underline }
.actions a { border:1px solid #ffffff8c; border-radius:9px; padding:9px 20px; font-size:15px }
.white { background:white; color:#3356d8; box-shadow:0 8px 22px #1722ab25; transition:transform .2s }
.white:hover { transform:translateY(-2px) }
h1 { margin:clamp(40px,5vw,78px) 0 18px; font-size:clamp(42px,4.3vw,70px); letter-spacing:.02em; line-height:1.22 }
p { margin:0; font-size:clamp(16px,1.35vw,20px); line-height:1.8 }
.phone { display:none }
.primary { width:198px; margin:32px auto 0; padding:16px; font-size:20px; border-radius:12px }
#preview { justify-content:center; gap:12px; padding:48px 0 22px }
button { background:#ffffff12; color:white; border:1px solid #ffffff69; border-radius:25px; padding:10px 24px; font:inherit; cursor:pointer }
button[aria-pressed=true], button:hover { border-color:white; background:#ffffff35; box-shadow:inset 0 0 0 1px white }
figure { max-width:1040px; padding:8px; background:#ffffff65; margin:auto; box-shadow:0 18px 50px #173cab24; border-radius:24px }
figure img { display:block; width:100%; height:auto; border-radius:17px }
.caption { margin:26px 20px 0; color:#536688; font-size:16px }
#start { padding:66px 5vw 90px; max-width:1260px; margin:auto }
h2 { font-size:32px; margin:0 0 42px }
.steps { display:grid; grid-template-columns:repeat(3,1fr); gap:4vw; text-align:left }
article > .el-icon { color:#365cdb; font-size:29px; background:#edf3ff; padding:12px; box-sizing:content-box; border-radius:16px }
article p { font-size:16px; color:#536688; min-height:88px }
article a { justify-content:flex-start; color:#3256d8 }
@media(max-width:850px){
  nav { display:none } header { gap:4px; padding:16px 0 } strong { font-size:17px; gap:6px } strong img { width:30px }
  .actions { gap:7px } .actions a { font-size:14px; padding:8px 11px }
  .phone { display:block } h1 { margin-top:48px; font-size:clamp(34px,9vw,46px) } h1 span { display:block }
  p { font-size:clamp(13px,3.7vw,16px) } .primary { margin-top:26px; font-size:17px; padding:13px; width:166px }
  #preview { gap:8px; padding:38px 0 16px } button { padding:9px 4vw; font-size:14px }
  figure { margin:0 -2vw; padding:4px; border-radius:14px } figure img { border-radius:10px }
  .sky::before { bottom:14% } .caption { font-size:14px; margin-top:20px }
  #start { padding:50px 7vw } h2 { font-size:24px; margin-bottom:12px }
  .steps { display:block } article { padding:22px 0 22px 56px; border-bottom:1px solid #e4ecf8 }
  article > .el-icon { float:left; margin-left:-56px; padding:10px; font-size:22px }
  article h3 { margin:0 } article p { min-height:0; margin:8px 0; font-size:15px }
}
</style>
