import { createApp, h } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  ElAlert,
  ElButton,
  ElCheckbox,
  ElCheckboxGroup,
  ElDialog,
  ElForm,
  ElFormItem,
  ElIcon,
  ElInput,
  ElInputNumber,
  ElProgress,
  ElRadio,
  ElRadioGroup,
  ElSwitch,
  ElTable,
  ElTableColumn,
  ElTag,
  ElConfigProvider,
} from 'element-plus'
import zhCn from 'element-plus/es/locale/lang/zh-cn'
import 'element-plus/dist/index.css'
import './style.css'
import './study.css'
import Parent from './Parent.vue'
import Lesson from './Lesson.vue'
import Notice from './Notice.vue'

document.addEventListener('contextmenu', (event) => event.preventDefault())
const label = getCurrentWindow().label
const page = label === 'lesson' ? Lesson : label === 'notice' ? Notice : Parent
const app = createApp({ render: () => h(ElConfigProvider, { locale: zhCn }, () => h(page)) })
for (const component of [
  ElAlert,
  ElButton,
  ElCheckbox,
  ElCheckboxGroup,
  ElDialog,
  ElForm,
  ElFormItem,
  ElIcon,
  ElInput,
  ElInputNumber,
  ElProgress,
  ElRadio,
  ElRadioGroup,
  ElSwitch,
  ElTable,
  ElTableColumn,
  ElTag,
]) {
  app.use(component)
}
app.mount('#app')
