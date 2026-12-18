import { createApp } from 'vue'
import ElementPlus from 'element-plus'
import zhCn from 'element-plus/es/locale/lang/zh-cn'
import 'element-plus/dist/index.css'
import {
  Box, Check, CircleClose, DataAnalysis, Download, EditPen, FolderAdd, FolderOpened, Histogram,
  Link, List, Menu, Monitor, Notebook, Reading, Refresh, RefreshLeft, RefreshRight, Right, Setting, ShoppingCart,
  Ticket, Unlock, Upload, User, VideoPause, VideoPlay, Wallet,
} from '@element-plus/icons-vue'
import App from './App.vue'
import router from './router'
import './style.css'

// 仅打包首页、控制台及移动导航使用的图标。
const ElementPlusIconsVue = {
  Box, Check, CircleClose, DataAnalysis, Download, EditPen, FolderAdd, FolderOpened, Histogram,
  Link, List, Menu, Monitor, Notebook, Reading, Refresh, RefreshLeft, RefreshRight, Right, Setting, ShoppingCart,
  Ticket, Unlock, Upload, User, VideoPause, VideoPlay, Wallet,
}
const app = createApp(App)
for (const [key, component] of Object.entries(ElementPlusIconsVue)) {
  app.component(key, component)
}
app.use(ElementPlus, { locale: zhCn })
app.use(router)
app.mount('#app')
