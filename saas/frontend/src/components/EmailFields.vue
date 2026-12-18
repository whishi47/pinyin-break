<template>
  <el-form-item label="邮箱" prop="email" :rules="[{ required:true, type:'email', message:'请输入有效邮箱' }]">
    <el-input v-model.trim="email" type="email" autocomplete="email" placeholder="常用邮箱地址" maxlength="254" />
  </el-form-item>
  <el-form-item label="邮箱验证码" prop="code" :rules="[{required:true, pattern:/^[0-9]{6}$/, message:'请输入六位验证码'}]">
    <div class="code-row">
      <el-input v-model.trim="code" inputmode="numeric" autocomplete="one-time-code" maxlength="6" placeholder="6 位数字" />
      <el-button :disabled="!!seconds || !email" :loading="sending" @click="send">{{ seconds ? seconds + ' 秒后重发' : '获取验证码' }}</el-button>
    </div>
  </el-form-item>
</template>
<script setup>
import { ref, onUnmounted } from 'vue'
import { ElMessage } from 'element-plus'
import { apiRequest } from '../api'
const props = defineProps({ purpose: {type:String, required:true} })
const email = defineModel('email')
const code = defineModel('code')
const seconds = ref(0)
const sending = ref(false)
let timer
async function send() {
  sending.value = true
  try {
    const result = await apiRequest('/api/v1/auth/email-code', {method:'POST', body:{email:email.value, purpose:props.purpose}})
    ElMessage.success(result.message)
    // 与服务端同一邮箱的重发间隔一致。
    seconds.value = 60
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    sending.value = false
  }
}
timer = setInterval(() => { if (seconds.value) seconds.value-- }, 1000)
onUnmounted(() => clearInterval(timer))
</script>
<style scoped>
.code-row { display:flex; width:100%; gap:10px }
</style>
