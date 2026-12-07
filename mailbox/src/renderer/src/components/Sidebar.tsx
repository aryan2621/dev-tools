import { useCallback, useEffect, useState } from 'react'
import type { Account, Rule, Settings } from '../../../shared/mail'
import { api } from '../api'
import { errorMessage } from '../lib'
import AppPasswordHelp from './AppPasswordHelp'

type Props = {
  accounts: Account[]
  filter: number | null
  onFilter: (id: number | null) => void
  screenerCount: number
  screenerActive: boolean
  onScreener: () => void
  onCompose: () => void
  onAccountsChanged: () => void
  onError: (msg: string) => void
}

const UNDO_OPTIONS = [
  ['0', 'Off'],
  ['5', '5 seconds'],
  ['10', '10 seconds'],
  ['20', '20 seconds'],
  ['30', '30 seconds']
]

export default function Sidebar({
  accounts,
  filter,
  onFilter,
  screenerCount,
  screenerActive,
  onScreener,
  onCompose,
  onAccountsChanged,
  onError
}: Props): React.JSX.Element {
  const [adding, setAdding] = useState(false)
  const [busy, setBusy] = useState(false)
  const [formError, setFormError] = useState('')
  const [settings, setSettings] = useState<Settings | null>(null)
  const [rules, setRules] = useState<Rule[]>([])

  useEffect(() => {
    api.getSettings().then(setSettings).catch((e) => onError(errorMessage(e)))
  }, [onError])

  const loadRules = useCallback(
    () => api.rulesList().then(setRules).catch((e) => onError(errorMessage(e))),
    [onError]
  )

  useEffect(() => {
    loadRules()
  }, [loadRules])

  const saveRule = async (fn: () => Promise<void>): Promise<void> => {
    try {
      await fn()
      loadRules()
    } catch (e) {
      onError(errorMessage(e))
    }
  }

  const addRule = (e: React.FormEvent<HTMLFormElement>): void => {
    e.preventDefault()
    const form = e.currentTarget
    const f = new FormData(form)
    saveRule(() => api.rulesAdd(f.get('field') as Rule['field'], String(f.get('contains')), f.get('action') as Rule['action'])).then(
      () => form.reset()
    )
  }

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
        {settings?.screener === '1' && (
          <div className={`nav-item${screenerActive ? ' active' : ''}`} onClick={onScreener}>
            Screener ({screenerCount})
          </div>
        )}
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
      {settings && (
        <section className="settings">
          <h4>Settings</h4>
          <label>
            Undo send
            <select value={settings.undoSeconds} onChange={(e) => saveSettings({ undoSeconds: e.target.value })}>
              {UNDO_OPTIONS.map(([v, l]) => (
                <option key={v} value={v}>
                  {l}
                </option>
              ))}
            </select>
          </label>
          <label>
            <input
              type="checkbox"
              checked={settings.screener === '1'}
              onChange={(e) => saveSettings({ screener: e.target.checked ? '1' : '0' })}
            />{' '}
            Screener for unknown senders
          </label>
          <label>
            Ollama model
            <input
              value={settings.ollamaModel}
              onChange={(e) => setSettings({ ...settings, ollamaModel: e.target.value })}
              onBlur={(e) => saveSettings({ ollamaModel: e.target.value.trim() })}
            />
          </label>
          <h4>Rules</h4>
          {rules.map((r) => (
            <div key={r.id} className="rule">
              {r.field} contains "{r.contains}" → {r.action}
              <button className="icon" title="Delete rule" onClick={() => saveRule(() => api.rulesDelete(r.id))}>
                ×
              </button>
            </div>
          ))}
          <form className="side-form" onSubmit={addRule}>
            <select name="field">
              <option value="from">From</option>
              <option value="subject">Subject</option>
            </select>
            <input name="contains" placeholder="contains…" required />
            <select name="action">
              <option value="archive">Archive</option>
              <option value="read">Mark read</option>
            </select>
            <button>Add</button>
          </form>
        </section>
      )}
    </aside>
  )
}
