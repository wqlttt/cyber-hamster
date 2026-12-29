import { nativeRequest } from './bookmarks.js'

// Chrome for Testing in headless mode advertises only the Chromium brand.
export function isChrome(nav = globalThis.navigator) {
  const agent = nav?.userAgent || ''
  if (/\b(?:Edg|OPR|Vivaldi)\//.test(agent) || nav?.brave) return false
  const brands = nav?.userAgentData?.brands
  if (brands?.length) {
    return brands.some(({ brand }) => brand === 'Google Chrome') || /\bHeadlessChrome\//.test(agent)
  }
  return /\b(?:Headless)?Chrome\//.test(agent)
}

// Keep this probe separate from the reading clock. Even when the service
// worker is starting up, an install and a panel can share one in-flight ping.
let pending
export function checkChrome() {
  if (!isChrome() || !chrome.runtime.sendNativeMessage) return Promise.resolve({ state: 'unsupported' })
  if (!pending) pending = ping().finally(() => { pending = undefined })
  return pending
}

async function ping() {
  let timer
  try {
    const { version } = chrome.runtime.getManifest()
    // The desktop bridge times out after eight seconds. Also bound a stalled
    // host process so a user can retry without reopening the panel.
    const response = await Promise.race([
      nativeRequest({ type: 'ping', version }),
      new Promise((_, reject) => { timer = setTimeout(() => reject(new Error('timeout')), 10000) }),
    ])
    if (response?.ok !== true || typeof response.version !== 'string' ||
        !/^\d+\.\d+\.\d+(?:[-+][\w.+-]+)?$/.test(response.version)) {
      return { state: 'incompatible' }
    }
    return { state: 'ready', version: response.version }
  } catch (error) {
    // Older hosts may support saving but reject the new ping operation.
    return { state: /格式有误|版本不符/.test(error.message) ? 'incompatible' : 'offline' }
  } finally {
    clearTimeout(timer)
  }
}
