import { reactive } from 'vue'

export const authState = reactive({
  loaded: false,
  authenticated: false,
  csrf: '',
  storageMode: 'local',
  user: null,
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
  authState.authenticated = !!data.authenticated
  authState.csrf = data.csrf || authState.csrf
  authState.storageMode = data.storage_mode || 'local'
  authState.user = data.user || null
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

export function uploadAssetFile(file, displayName, onProgress) {
  return new Promise((resolve, reject) => {
    const fd = new FormData()
    fd.append('csrf', authState.csrf)
    fd.append('name', displayName || file.name)
    fd.append('file', file, displayName || file.name)

    const xhr = new XMLHttpRequest()
    xhr.open('POST', '/api/v1/assets/upload', true)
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
    xhr.onerror = () => reject(new Error('网络连接中断，上传失败'))
    xhr.send(fd)
  })
}
