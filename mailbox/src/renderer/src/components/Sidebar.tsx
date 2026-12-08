import { useEffect, useState } from 'react'
import type { Account, PendingSend, Settings, View } from '../../../shared/mail'
import { api } from '../api'
import { VIEWS, errorMessage } from '../lib'
import AppPasswordHelp from './AppPasswordHelp'
import SettingsDialog from './SettingsDialog'
import Icon from './Icon'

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
      <nav aria-label="Mailboxes">
        {VIEWS.map(([v, name]) => (
          <button key={v} className={`nav-item${view === v ? ' active' : ''}`} aria-current={view === v} onClick={() => onView(v)}>
            {name}
          </button>
        ))}
        {settings?.screener === '1' && (
          <button
            className={`nav-item${view === 'screener' ? ' active' : ''}`}
            aria-current={view === 'screener'}
            onClick={() => onView('screener')}
          >
            Screener
            {screenerCount > 0 && <span className="nav-count">{screenerCount}</span>}
          </button>
        )}
        {labels.length > 0 && <h4 className="nav-heading">Labels</h4>}
        {labels.map((l) => (
          <button
            key={l}
            className={`nav-item${view === `label:${l}` ? ' active' : ''}`}
            aria-current={view === `label:${l}`}
            onClick={() => onView(`label:${l}`)}
          >
            <span className="nav-label" title={l}>
              {l}
            </span>
          </button>
        ))}
        <h4 className="nav-heading">Accounts</h4>
        {accounts.length > 1 && (
          <button className={`nav-item account${filter === null ? ' current' : ''}`} aria-pressed={filter === null} onClick={() => onFilter(null)}>
            All accounts
          </button>
        )}
        {accounts.map((a) => (
          <div key={a.id} className="nav-row">
            <button
              className={`nav-item account${filter === a.id || accounts.length === 1 ? ' current' : ''}`}
              aria-pressed={filter === a.id}
              onClick={() => onFilter(filter === a.id ? null : a.id)}
            >
              <span className="nav-label" title={a.email}>
                {a.email}
              </span>
            </button>
            <button className="icon nav-remove" aria-label={`Remove ${a.email}`} title="Remove account" onClick={() => remove(a)}>
              <Icon name="x" />
            </button>
          </div>
        ))}
        <button className="nav-item quiet" onClick={() => setAdding((v) => !v)}>
          {adding ? 'Cancel' : '+ Add account'}
        </button>
      </nav>
      {adding && (
        <form className="side-form" onSubmit={add}>
          <input name="email" type="email" placeholder="Email" aria-label="Email" required />
          <input name="pass" type="password" placeholder="Google app password" aria-label="Google app password" required />
          <input name="name" placeholder="Display name" aria-label="Display name" />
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
              <button className="link" onClick={() => cancelPending(p.id)}>
                Cancel send
              </button>
            </div>
          ))}
        </section>
      )}
      {settings && <SettingsDialog settings={settings} onEdit={setSettings} onSave={saveSettings} onError={onError} />}
    </aside>
  )
}
