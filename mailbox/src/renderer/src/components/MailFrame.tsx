import { useMemo, useState } from 'react'
import { openUrl } from '@tauri-apps/plugin-opener'
import { cleanUrl, isTrackingImage } from '../../../shared/trackers'

const OPENABLE = new Set(['http:', 'https:', 'mailto:'])

function sanitize(html: string): string {
  const doc = new DOMParser().parseFromString(html, 'text/html')
  doc.querySelectorAll('img').forEach((img) => {
    if (isTrackingImage(img.getAttribute('src') ?? '', img.getAttribute('width'), img.getAttribute('height'))) img.remove()
  })
  doc.querySelectorAll('a[href]').forEach((a) => a.setAttribute('href', cleanUrl(a.getAttribute('href') ?? '')))
  return doc.documentElement.outerHTML
}

export default function MailFrame({ html, loadImages }: { html: string; loadImages: boolean }) {
  const csp = `default-src 'none'; style-src 'unsafe-inline'; font-src data:; img-src data: ${loadImages ? 'https: http:' : ''}`
  const [ready, setReady] = useState(false)
  const clean = useMemo(() => sanitize(html), [html])
  return (
    <>
      {!ready && <div className="spinner" role="status" aria-label="Loading" />}
      <iframe
        className={ready ? 'mail-frame' : 'mail-frame loading'}
        sandbox="allow-same-origin"
        srcDoc={`<meta http-equiv="Content-Security-Policy" content="${csp}"><base target="_blank">${clean}`}
        onLoad={(e) => {
          const f = e.currentTarget
          f.contentDocument?.addEventListener('click', (ev) => {
            const a = (ev.target as Element).closest('a')
            if (!a) return
            ev.preventDefault()
            const url = a.href
            if (url && OPENABLE.has(new URL(url).protocol)) openUrl(url).catch(() => {})
          })
          const h = f.contentDocument?.documentElement.scrollHeight
          if (h) f.style.height = `${h}px`
          setReady(true)
        }}
      />
    </>
  )
}
