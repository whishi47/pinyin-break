import { reactive } from 'vue'

export const authState = reactive({
  loaded: false,
  mailEnabled: false,
  authenticated: false,
  csrf: '',
  storageMode: 'local',
  releaseVersion: '',
  user: null,
  store: {
    announcement: '',
    buy_url: '',
    contact_text: '',
    buy_guide: '',
    price_basic: '¥29.9 / 永久买断',
    price_pro: '¥49 / 年',
    price_plus: '¥99 / 年',
    price_addon_2g: '¥19 / 年',
    price_addon_5g: '¥39 / 年',
  },
  meta: {
    subjects: [],
    modes: [],
    key_presets: [],
    key_type_labels: {},
    tiers: [],
  },
})

function applyMe(data) {
  authState.loaded = true
  authState.mailEnabled = !!data.mail_enabled
  authState.authenticated = !!data.authenticated
  authState.csrf = data.csrf || authState.csrf
  authState.storageMode = data.storage_mode || 'local'
  if (data.release_version) authState.releaseVersion = data.release_version
  authState.user = data.user || null
  if (data.store) authState.store = { ...authState.store, ...data.store }
  if (data.meta) authState.meta = data.meta
}

export async function refreshMe() {
  const res = await fetch('/api/v1/me', { credentials: 'same-origin' })
  const data = await res.json()
  applyMe(data)
  return data
}

export async function apiRequest(url, options = {}) {
  const method = (options.method || 'GET').toUpperCase()
  const headers = {
    Accept: 'application/json',
    ...(options.headers || {}),
  }
  if (method !== 'GET' && method !== 'HEAD') {
    if (!authState.csrf) await refreshMe()
    headers['X-CSRF-Token'] = authState.csrf
  }
  let body = options.body
  if (body && !(body instanceof FormData) && typeof body === 'object') {
    headers['Content-Type'] = 'application/json'
    body = JSON.stringify(body)
  }
  const res = await fetch(url, {
    ...options,
    method,
    headers,
    body,
    credentials: 'same-origin',
  })
  const text = await res.text()
  let data = {}
  try {
    data = text ? JSON.parse(text) : {}
  } catch {
    data = { ok: false, error: `服务器返回异常 (${res.status})` }
  }
  if (res.status === 401) {
    authState.authenticated = false
    authState.user = null
  }
  if (!res.ok || data.ok === false) {
    throw new Error(data.error || `请求失败 (${res.status})`)
  }
  if ('authenticated' in data) {
    applyMe(data)
  }
  return data
}

export function createUploadTask(url, file, displayName, onProgress) {
  const xhr = new XMLHttpRequest()
  const promise = new Promise((resolve, reject) => {
    const fd = new FormData()
    fd.append('csrf', authState.csrf)
    if (displayName) fd.append('name', displayName)
    fd.append('file', file, displayName || file.name)

    xhr.open('POST', url, true)
    xhr.withCredentials = true
    xhr.setRequestHeader('X-CSRF-Token', authState.csrf)
    xhr.setRequestHeader('Accept', 'application/json')

    xhr.upload.onprogress = (evt) => {
      if (evt.lengthComputable && onProgress) {
        onProgress(Math.round((evt.loaded / evt.total) * 100))
      }
    }
    xhr.onload = () => {
      try {
        const data = JSON.parse(xhr.responseText || '{}')
        if (xhr.status >= 200 && xhr.status < 300 && data.ok) {
          resolve(data)
        } else {
          reject(new Error(data.error || `上传失败 (${xhr.status})`))
        }
      } catch {
        reject(new Error(`上传失败 (${xhr.status})`))
      }
    }
    xhr.onabort = () => reject(new Error('UPLOAD_ABORTED'))
    xhr.onerror = () => reject(new Error('网络连接中断，上传失败'))
    xhr.send(fd)
  })
  return {
    promise,
    abort: () => xhr.abort(),
  }
}
