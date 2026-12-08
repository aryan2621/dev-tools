import { useRef } from 'react'
import { openUrl } from '@tauri-apps/plugin-opener'

const STEPS: [string, string, string][] = [
  ['Turn on 2-Step Verification', 'App passwords only appear once it is on.', 'https://myaccount.google.com/signinoptions/twosv'],
  ['Create an app password', 'Name it "Mailbox" and copy the 16-letter code. Spaces are fine.', 'https://myaccount.google.com/apppasswords'],
  ['Make sure IMAP is on', 'Gmail settings → Forwarding and POP/IMAP → Enable IMAP.', 'https://mail.google.com/mail/u/0/#settings/fwdandpop']
]

export default function AppPasswordHelp(): React.JSX.Element {
  const ref = useRef<HTMLDialogElement>(null)

  return (
    <>
      <button type="button" className="link" onClick={() => ref.current?.showModal()}>
        How do I get an app password?
      </button>
      <dialog ref={ref} className="help-dialog" onClick={(e) => e.target === ref.current && ref.current.close()}>
        <h3>Connect a Gmail account</h3>
        <ol>
          {STEPS.map(([title, detail, url]) => (
            <li key={url}>
              <button type="button" className="link" onClick={() => openUrl(url).catch(() => {})}>
                {title}
              </button>
              <div>{detail}</div>
              <div className="help-url">
                <input readOnly value={url} onFocus={(e) => e.currentTarget.select()} />
                <button type="button" onClick={() => navigator.clipboard.writeText(url).catch(() => {})}>
                  Copy
                </button>
              </div>
            </li>
          ))}
          <li>
            <strong>Sign in here</strong>
            <div>Enter your Gmail address and paste the app password. Your normal Google password will not work.</div>
          </li>
        </ol>
        <p className="help-note">The app password is stored in your macOS Keychain and only used to talk to Gmail.</p>
        <button type="button" className="primary" onClick={() => ref.current?.close()}>
          Got it
        </button>
      </dialog>
    </>
  )
}
