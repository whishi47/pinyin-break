<template>
  <p v-if="authState.user?.email">已验证邮箱 · {{ authState.user.email }}</p>
  <el-collapse v-else-if="authState.mailEnabled">
    <el-collapse-item title="绑定邮箱，用于登录和找回密码">
      <el-form ref="formEl" :model="form" label-position="top" @submit.prevent="bind">
        <EmailFields v-model:email="form.email" v-model:code="form.code" purpose="bind" />
        <el-form-item prop="password" label="验证当前密码" :rules="[{required:true,message:'请输入当前密码'}]">
          <el-input v-model="form.password" type="password" autocomplete="current-password"/>
        </el-form-item>
        <el-button type="primary" native-type="submit" :loading="busy">确认绑定</el-button>
      </el-form>
    </el-collapse-item>
  </el-collapse>
</template>
<script setup>
import { reactive, ref } from 'vue'
import { ElMessage } from 'element-plus'
import { apiRequest, authState } from '../api'
import EmailFields from './EmailFields.vue'
const form = reactive({email:'',code:'',password:''})
const formEl = ref()
const busy = ref(false)
async function bind() {
  if (!await formEl.value.validate().catch(() => false)) return
  busy.value = true
  try {
    const result = await apiRequest('/api/v1/auth/bind', {method:'POST',body:form})
    form.password = form.code = ''
    ElMessage.success(result.message)
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    busy.value = false
  }
}
</script>
