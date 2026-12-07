import { useState } from 'react'
import { openUrl } from '@tauri-apps/plugin-opener'

const OPENABLE = new Set(['http:', 'https:', 'mailto:'])

export default function MailFrame({ html, loadImages }: { html: string; loadImages: boolean }) {
  const csp = `default-src 'none'; style-src 'unsafe-inline'; font-src data:; img-src data: ${loadImages ? 'https: http:' : ''}`
  const [ready, setReady] = useState(false)
  return (
    <>
      {!ready && <div className="spinner" role="status" aria-label="Loading" />}
      <iframe
        className={ready ? 'mail-frame' : 'mail-frame loading'}
        sandbox="allow-same-origin"
        srcDoc={`<meta http-equiv="Content-Security-Policy" content="${csp}"><base target="_blank">${html}`}
        onLoad={(e) => {
          const f = e.currentTarget
          f.contentDocument?.addEventListener('click', (ev) => {
            const a = (ev.target as Element).closest('a')
            if (!a) return
            ev.preventDefault()
            const url = a.href
            if (url && OPENABLE.has(new URL(url).protocol)) openUrl(url)
          })
          const h = f.contentDocument?.documentElement.scrollHeight
          if (h) f.style.height = `${h}px`
          setReady(true)
        }}
      />
    </>
  )
}
