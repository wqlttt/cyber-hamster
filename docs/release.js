// Links resolve directly through GitHub, even when its API is unavailable.
try {
  const response = await fetch('https://api.github.com/repos/wqlttt/cyber-hamster/releases/latest', {
    referrerPolicy: 'no-referrer',
  })
  if (response.ok) {
    const { tag_name, draft, prerelease } = await response.json()
    if (!draft && !prerelease && /^v\d+\.\d+\.\d+$/.test(tag_name)) {
      document.getElementById('release-label').textContent = `${tag_name} 发布说明`
    }
  }
} catch {
  // Keep the unversioned release label for offline or malformed responses.
}
