const TRACKER_HOSTS = ['google-analytics.com', 'doubleclick.net', 'list-manage.com', 'mandrillapp.com', 'hubspotemail.net', 'mailtrack.io', 'sendgrid.net', 'open.convertkit.com']
const TRACKING_PARAMS = /^(utm_.*|mc_eid|fbclid|gclid)$/

export function cleanUrl(url: string): string {
  try {
    const u = new URL(url)
    const bad = [...u.searchParams.keys()].filter((k) => TRACKING_PARAMS.test(k))
    if (!bad.length) return url
    bad.forEach((k) => u.searchParams.delete(k))
    return u.toString()
  } catch {
    return url
  }
}

export function isTrackingImage(src: string, width: string | null, height: string | null): boolean {
  const tiny = (v: string | null) => v !== null && /^[01](px)?$/.test(v.trim())
  if (tiny(width) || tiny(height)) return true
  try {
    const host = new URL(src).hostname
    return TRACKER_HOSTS.some((h) => host === h || host.endsWith(`.${h}`))
  } catch {
    return false
  }
}
