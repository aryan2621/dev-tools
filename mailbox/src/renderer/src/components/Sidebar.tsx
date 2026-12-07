import { useEffect, useState } from 'react'
import type { Account, PendingSend, Settings, View } from '../../../shared/mail'
import { api } from '../api'
import { errorMessage } from '../lib'
import AppPasswordHelp from './AppPasswordHelp'
import SettingsDialog from './SettingsDialog'

type Props = {
  accounts: Account[]
  filter: number | null
  onFilter: (id: number | null) => void
  view: View
  onView: (view: View) => void
  labels: string[]
  screenerCount: number
  onCompose: () => void
  onAccountsChanged: () => void
  onError: (msg: string) => void
}

const VIEWS: [View, string][] = [
  ['inbox', 'Inbox'],
  ['starred', 'Starred'],
  ['pinned', 'Pinned'],
  ['snoozed', 'Snoozed'],
  ['sent', 'Sent'],
  ['drafts', 'Drafts'],
  ['all', 'All Mail']
]

export default function Sidebar({
  accounts,
  filter,
  onFilter,
  view,
  onView,
  labels,
  screenerCount,
  onCompose,
  onAccountsChanged,
  onError
}: Props): React.JSX.Element {
  const [adding, setAdding] = useState(false)
  const [busy, setBusy] = useState(false)
  const [formError, setFormError] = useState('')
  const [settings, setSettings] = useState<Settings | null>(null)
  const [pending, setPending] = useState<PendingSend[]>([])

  useEffect(() => {
    const load = (): void => {
      api.outboxList().then(setPending).catch((e) => onError(errorMessage(e)))
    }
    load()
    return api.onMailChanged(load)
  }, [onError])

  const cancelPending = (id: number): void => {
    api
      .cancelSend(id)
      .then(() => api.outboxList().then(setPending))
      .catch((e) => onError(errorMessage(e)))
  }

  useEffect(() => {
    api.getSettings().then(setSettings).catch((e) => onError(errorMessage(e)))
  }, [onError])

  const saveSettings = (patch: Partial<Settings>): void => {
    setSettings((s) => (s ? { ...s, ...patch } : s))
    api
      .setSettings(patch)
      .then(() => {
        onAccountsChanged()
        if (patch.screener === '0') onFilter(filter)
      })
      .catch((e) => onError(errorMessage(e)))
  }

  const remove = async (a: Account): Promise<void> => {
    if (!window.confirm(`Remove ${a.email}? Its local mail will be deleted.`)) return
    try {
      await api.removeAccount(a.id)
      if (filter === a.id) onFilter(null)
      onAccountsChanged()
    } catch (e) {
      onError(errorMessage(e))
    }
  }

  const add = async (e: React.FormEvent<HTMLFormElement>): Promise<void> => {
    e.preventDefault()
    const f = new FormData(e.currentTarget)
    setBusy(true)
    setFormError('')
    try {
      await api.addAccount(String(f.get('email')), String(f.get('pass')), String(f.get('name')))
      setAdding(false)
      onAccountsChanged()
    } catch (err) {
      setFormError(errorMessage(err))
    } finally {
      setBusy(false)
    }
  }

  return (
    <aside className="sidebar">
      <button className="primary" onClick={onCompose} disabled={!accounts.length}>
        Compose
      </button>
      <nav>
        <div className={`nav-item${filter === null ? ' active' : ''}`} onClick={() => onFilter(null)}>
          All inboxes
        </div>
        {VIEWS.map(([v, name]) => (
          <div key={v} className={`nav-item${view === v ? ' active' : ''}`} onClick={() => onView(v)}>
            {name}
          </div>
        ))}
        {settings?.screener === '1' && (
          <div className={`nav-item${view === 'screener' ? ' active' : ''}`} onClick={() => onView('screener')}>
            Screener ({screenerCount})
          </div>
        )}
        {labels.length > 0 && <div className="nav-heading">Labels</div>}
        {labels.map((l) => (
          <div key={l} className={`nav-item${view === `label:${l}` ? ' active' : ''}`} onClick={() => onView(`label:${l}`)}>
            <span className="nav-label" title={l}>
              {l}
            </span>
          </div>
        ))}
        <div className="nav-heading">Accounts</div>
        {accounts.map((a) => (
          <div key={a.id} className={`nav-item${filter === a.id ? ' active' : ''}`} onClick={() => onFilter(a.id)}>
            <span className="nav-label" title={a.email}>
              {a.email}
            </span>
            <button
              className="icon"
              title="Remove account"
              onClick={(e) => {
                e.stopPropagation()
                remove(a)
              }}
            >
              ×
            </button>
          </div>
        ))}
      </nav>
      <button onClick={() => setAdding((v) => !v)}>{adding ? 'Cancel' : 'Add account'}</button>
      {adding && (
        <form className="side-form" onSubmit={add}>
          <input name="email" type="email" placeholder="Email" required />
          <input name="pass" type="password" placeholder="Google app password" required />
          <input name="name" placeholder="Display name" />
          <button className="primary" disabled={busy}>
            {busy ? 'Signing in…' : 'Sign in'}
          </button>
          {formError && <div className="error">{formError}</div>}
          <AppPasswordHelp />
        </form>
      )}
      {pending.length > 0 && (
        <section className="settings scheduled">
          <h4>Scheduled ({pending.length})</h4>
          {pending.map((p) => (
            <div key={p.id} className="scheduled-item">
              <div className="nav-label" title={p.to}>
                {p.subject || '(no subject)'} to {p.to}
              </div>
              <small>{new Date(p.sendAt).toLocaleString()}</small>
              {p.error && <div className="error">{p.error}</div>}
              <button onClick={() => cancelPending(p.id)}>Cancel</button>
            </div>
          ))}
        </section>
      )}
      {settings && <SettingsDialog settings={settings} onEdit={setSettings} onSave={saveSettings} onError={onError} />}
    </aside>
  )
}
