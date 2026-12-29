const retention = 90 * 86400000
const maxGap = 75000 // Two missed 30 s alarms usually mean the device slept.
const sensitive = /^(?:(?:access|refresh|id|auth)[_-]?)?token$|^(?:code|password|passwd|secret|api[_-]?key|session(?:id)?|client_secret|sig|signature|x-amz-signature|x-goog-signature)$/i

function privateHost(host) {
  // Skip literal IP addresses, single-label hostnames and common intranet suffixes.
  host = host.replace(/\.+$/, '')
  return !host.includes('.') || host.includes('..') || /^\d+(?:\.\d+){3}$/.test(host) ||
    /(?:^|\.)(?:localhost|local|lan|internal|home\.arpa|localdomain)$/.test(host)
}

// Inspect only browser-provided tab metadata. Never read the page, cookies or PDF.
export function pageFor(tab) {
  if (!tab?.active || tab.incognito || tab.discarded || tab.frozen || !tab.url) return null
  let url
  try {
    url = new URL(tab.url)
  } catch {
    return null
  }
  if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password ||
      privateHost(url.hostname) || url.href.length > 8192) return null
  const fragment = new URLSearchParams(url.hash.slice(1).replace(/^.*?\?/, ''))
  for (const key of [...url.searchParams.keys(), ...fragment.keys()]) {
    if (sensitive.test(key)) return null
  }
  const title = Array.from((tab.title || '').trim()).slice(0, 500).join('')
  return { tabId: tab.id, url: url.href, title: title || url.hostname }
}

// Each observation closes the previous interval, then starts at most one clock.
// `clock` belongs to storage.session so a worker restart can resume it, but
// browser downtime is never credited to a page left open on the previous run.
export function advance(entries, clock, page, now, event = {}) {
  const same = page && clock && clock.tabId === page.tabId && clock.url === page.url
  const elapsed = clock ? now - clock.at : 0
  const valid = elapsed >= 0 && elapsed <= maxGap
  const recent = entries.filter((e) => now - e.lastAt < retention)
  if (clock?.url && valid && elapsed > 0) {
    const index = recent.findIndex((e) => e.url === clock.url)
    const previous = index < 0 ? null : recent.splice(index, 1)[0]
    recent.unshift({
      url: clock.url,
      title: same ? page.title : clock.title,
      ms: (previous?.ms || 0) + elapsed,
      lastAt: now,
      visits: (previous?.visits || 0) + (clock.counted && previous ? 0 : 1),
    })
  }
  const clear = event.type === 'clear'
  const remove = event.type === 'remove' ? event.url : null
  const kept = clear ? [] : recent.filter((e) => e.url !== remove).slice(0, 500)
  // Deleting an open page should not make it reappear on the next alarm,
  // even if the browser goes idle in between. Keep only the tab id.
  let next = null
  if (page && (clear || page.url === remove)) {
    next = { muted: page.tabId }
  } else if (clock?.muted != null && !event.paused && event.navigation !== clock.muted &&
             (!page || page.tabId === clock.muted)) {
    next = clock
  } else if (page) {
    next = { ...page, at: now, counted: !!(same && valid && (clock.counted || elapsed > 0)) }
  }
  return { entries: kept, clock: next }
}
