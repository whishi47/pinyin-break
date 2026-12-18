<template>
  <main class="auth-page">
    <section>
      <router-link to="/" class="logo"><img src="../assets/book.svg" alt="">学习休息站</router-link>
      <h1>{{ titles[mode] }}</h1>
      <p v-if="reset">使用已验证的邮箱重置登录密码。</p>
      <p v-else-if="signup">{{ useMail ? '验证邮箱后，可用邮箱登录和找回密码。' : '已有账号也可以直接登录。' }}</p>
      <p v-else>登录后查看游戏用时，安排今天的学习任务。</p>
      <el-alert v-if="reset && !authState.mailEnabled" :closable="false" type="info"
        :title="'邮箱找回尚未启用，请联系管理员重置密码。' + (authState.store.contact_text || '')"/>
      <el-form v-else ref="formEl" :key="mode" :model="form" :rules="rules" label-position="top" size="large" @submit.prevent="submit">
        <EmailFields v-if="useMail" v-model:email="form.email" v-model:code="form.code" :purpose="reset ? 'reset' : 'register'" />
        <el-form-item v-else :label="signup ? '用户名' : '邮箱或原账号'" prop="username">
          <el-input v-model.trim="form.username" autocomplete="username" :placeholder="signup ? '3–32 位字母、数字或下划线' : '输入邮箱、用户名或手机号'" />
        </el-form-item>
        <el-form-item :label="reset ? '新密码' : '密码'" prop="password">
          <el-input v-model="form.password" type="password" :autocomplete="login ? 'current-password' : 'new-password'" show-password placeholder="至少 6 位密码"/>
        </el-form-item>
        <div class="forgot" v-if="login"><router-link to="/forgot">忘记密码？</router-link></div>
        <el-form-item v-else label="确认密码" prop="confirm">
          <el-input v-model="form.confirm" type="password" autocomplete="new-password" show-password placeholder="再次输入密码"/>
        </el-form-item>
        <el-form-item v-if="signup" label="激活卡密（选填）">
          <el-input v-model.trim="form.license_code" placeholder="也可以登录后兑换"/>
        </el-form-item>
        <el-button type="primary" native-type="submit" :loading="busy">{{ login ? '登录家长端' : signup ? '注册并进入' : '重置密码' }}</el-button>
      </el-form>
      <div class="switch"><router-link :to="login ? '/register' : '/login'">{{ login ? '还没有账号？免费注册' : '返回登录' }}</router-link>
        <router-link to="/">产品首页</router-link>
      </div>
    </section>
  </main>
</template>
<script setup>
import { ref, computed, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ElMessage } from 'element-plus'
import { authState, apiRequest } from '../api'
import EmailFields from '../components/EmailFields.vue'
const route = useRoute()
const router = useRouter()
const titles = { login:'家长登录', register:'注册家长账号', forgot:'找回密码' }
const mode = computed(() => route.meta.authMode)
const login = computed(() => mode.value === 'login')
const signup = computed(() => mode.value === 'register')
const reset = computed(() => mode.value === 'forgot')
// 发件服务启用前保留原用户名注册入口。
const useMail = computed(() => !login.value && authState.mailEnabled)
const form = ref({})
const busy = ref(false)
const formEl = ref()
watch(mode, () => { form.value = {} }, {immediate:true})
const rules = {
  username: [{required:true, message:'请输入账号'}],
  password: [{required:true, min:6, max:128, message:'请输入 6–128 位密码'}],
  confirm: [{validator: (_,value,done) => done(value === form.value.password ? undefined : new Error('两次密码不一致'))}],
}
async function submit() {
  if (busy.value || !await formEl.value.validate().catch(() => false)) return
  busy.value = true
  try {
    const result = await apiRequest('/api/v1/auth/' + (reset.value ? 'reset' : mode.value), {method:'POST',body:form.value})
    if (result.message) ElMessage.success(result.message)
    await router.replace(reset.value ? '/login' : '/dashboard')
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    busy.value = false
  }
}
</script>
<style scoped>
.auth-page { display:grid; place-items:center; padding:32px 16px; min-height:100dvh; background:linear-gradient(125deg,#5141e6,#3888f1 62%,#20c3e7) }
section { background:white; width:min(440px,100%); padding:clamp(23px,5vw,40px); border-radius:24px; box-shadow:0 25px 65px #1e286f38 }
.logo { display:inline-flex; align-items:center; gap:10px; color:#142644; font-size:18px; font-weight:bold }
.logo img { width:36px }
h1 { margin:26px 0 8px; font-size:28px; color:#122344 }
p { margin:0 0 26px; color:#5f6f8b; line-height:1.6; font-size:14px }
a { text-decoration:none; color:#3758d8 }
.forgot { text-align:right; font-size:14px; margin:-6px 0 20px }
.switch { display:flex; justify-content:space-between; font-size:14px; margin-top:22px }
.switch a:last-child { color:#586987 }
form > .el-button { width:100%; height:46px; font-size:16px }
</style>
