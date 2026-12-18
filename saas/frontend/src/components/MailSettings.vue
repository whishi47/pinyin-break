<template>
  <section v-loading="busy">
    <h3>发件邮箱</h3>
    <p>用于注册、绑定邮箱和找回密码。建议先保存并发送测试邮件，确认收到后再启用。</p>
    <el-form ref="formEl" :model="form" :rules="rules" label-position="top" @submit.prevent="save">
      <el-form-item label="发件邮箱（SMTP 登录账号）" prop="sender">
        <el-input v-model.trim="form.sender" type="email" placeholder="name@example.com" />
      </el-form-item>
      <el-form-item label="SMTP 服务器" prop="host">
        <el-input v-model.trim="form.host" placeholder="smtp.example.com" />
      </el-form-item>
      <el-form-item label="加密连接" prop="port">
        <el-select v-model="form.port"><el-option label="SSL / TLS · 465" :value="465"/><el-option label="STARTTLS · 587" :value="587"/></el-select>
      </el-form-item>
      <el-form-item label="SMTP 授权码" prop="password">
        <el-input v-model="form.password" type="password" autocomplete="new-password" :placeholder="stored ? '留空保留原授权码，更换邮箱或服务器需重填' : '输入邮箱服务商提供的授权码'" />
      </el-form-item>
      <el-form-item label="启用邮箱验证"><el-switch v-model="form.enabled"/></el-form-item>
      <el-button type="primary" native-type="submit" :loading="busy">保存发件设置</el-button>
      <el-button :disabled="!stored || busy" @click="test">发送测试邮件</el-button>
    </el-form>
    <el-divider/>
  </section>
</template>
<script setup>
import { ref, reactive, onMounted } from 'vue'
import { ElMessage } from 'element-plus'
import { apiRequest, refreshMe } from '../api'
const form = reactive({ sender:'', host:'', port:465, password:'', enabled:false })
const stored = ref(false)
const busy = ref(false)
const formEl = ref()
const rules = {
  sender: [{required:true, type:'email', message:'请输入有效邮箱'}],
  host: [{required:true, message:'请填写服务器域名'}],
  password: [{validator: (_,v,done) => done(v || stored.value ? undefined : new Error('请输入授权码'))}],
}
async function request(action) {
  busy.value = true
  try {
    await action()
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    busy.value = false
  }
}
async function load(options) {
  const result = await apiRequest('/api/v1/admin/mail', options)
  Object.assign(form, result.settings, {password:''})
  stored.value = !!form.sender
}
async function save() {
  if (!await formEl.value.validate().catch(() => false)) return
  await request(async () => {
    await load({method:'POST', body:form})
    await refreshMe()
    ElMessage.success('发件设置已保存')
  })
}
function test() {
  return request(async () => {
    const result = await apiRequest('/api/v1/admin/mail/test', {method:'POST'})
    ElMessage.success(result.message)
  })
}
onMounted(() => request(() => load()))
</script>
<style scoped>
section { max-width:540px }
section p { font-size:14px; line-height:1.7; color:#52637b }
</style>
