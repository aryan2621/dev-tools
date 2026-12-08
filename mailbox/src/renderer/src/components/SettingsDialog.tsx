import { useCallback, useEffect, useRef, useState } from 'react'
import type { Account, Rule, Settings } from '../../../shared/mail'
import { api } from '../api'
import { errorMessage } from '../lib'

type Props = {
  settings: Settings
  onEdit: (s: Settings) => void
  onSave: (patch: Partial<Settings>) => void
  onError: (msg: string) => void
}

const TABS = ['General', 'Signatures', 'Sending', 'Rules', 'Integrations'] as const
type Tab = (typeof TABS)[number]

const UNDO_OPTIONS = [
  ['0', 'Off'],
  ['5', '5 seconds'],
  ['10', '10 seconds'],
  ['20', '20 seconds'],
  ['30', '30 seconds']
]

export default function SettingsDialog({ settings, onEdit, onSave, onError }: Props): React.JSX.Element {
  const ref = useRef<HTMLDialogElement>(null)
  const [rules, setRules] = useState<Rule[]>([])
  const [bgSender, setBgSender] = useState(false)
  const [mcp, setMcp] = useState<boolean | null>(null)
  const [exe, setExe] = useState('')
  const [sigs, setSigs] = useState<{ account: Account; text: string }[]>([])

  useEffect(() => {
    api
      .listAccounts()
      .then((accs) => Promise.all(accs.map(async (account) => ({ account, text: await api.signature(account.id) }))))
      .then(setSigs)
      .catch((e) => onError(errorMessage(e)))
  }, [onError])

  useEffect(() => {
    api.backgroundSender().then(setBgSender).catch((e) => onError(errorMessage(e)))
    api.appExePath().then(setExe).catch((e) => onError(errorMessage(e)))
    api.mcpRegistered().then(setMcp).catch((e) => onError(errorMessage(e)))
  }, [onError])

  const toggleBgSender = (on: boolean): void => {
    api
      .setBackgroundSender(on)
      .then(() => setBgSender(on))
      .catch((e) => onError(errorMessage(e)))
  }

  const mcpConfig = JSON.stringify({ mcpServers: { mailbox: { command: exe, args: ['--mcp'] } } }, null, 2)

  const toggleMcp = (on: boolean): void => {
    setMcp(null)
    api
      .setMcpRegistered(on)
      .then(() => setMcp(on))
      .catch((e) => {
        setMcp(!on)
        onError(errorMessage(e))
      })
  }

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

  const [tab, setTab] = useState<Tab>('General')

  return (
    <>
      <button className="settings-open" onClick={() => ref.current?.showModal()}>
        Settings
      </button>
      <dialog ref={ref} className="settings-dialog" onClick={(e) => e.target === ref.current && ref.current.close()}>
        <header>
          <h3>Settings</h3>
          <button className="icon" title="Close" onClick={() => ref.current?.close()}>
            ×
          </button>
        </header>
        <div className="settings-body">
          <nav>
            {TABS.map((t) => (
              <button key={t} className={t === tab ? 'active' : ''} onClick={() => setTab(t)}>
                {t}
              </button>
            ))}
          </nav>
          <section className="settings-pane">
            {tab === 'General' && (
              <>
                <div className="set-row">
                  <span>Screener for unknown senders</span>
                  <input
                    type="checkbox"
                    checked={settings.screener === '1'}
                    onChange={(e) => onSave({ screener: e.target.checked ? '1' : '0' })}
                  />
                </div>
                <div className="set-row">
                  <span>Notifications and Dock badge</span>
                  <input
                    type="checkbox"
                    checked={settings.notify === '1'}
                    onChange={(e) => onSave({ notify: e.target.checked ? '1' : '0' })}
                  />
                </div>
                <div className="set-row">
                  <span>Ollama model</span>
                  <input
                    value={settings.ollamaModel}
                    onChange={(e) => onEdit({ ...settings, ollamaModel: e.target.value })}
                    onBlur={(e) => onSave({ ollamaModel: e.target.value.trim() })}
                  />
                </div>
              </>
            )}
            {tab === 'Signatures' &&
              sigs.map(({ account, text }) => (
                <div key={account.id} className="set-row">
                  <span>{account.email}</span>
                  <textarea
                    value={text}
                    onChange={(e) => setSigs((l) => l.map((x) => (x.account.id === account.id ? { ...x, text: e.target.value } : x)))}
                    onBlur={(e) => api.setSignature(account.id, e.target.value).catch((err) => onError(errorMessage(err)))}
                  />
                </div>
              ))}
            {tab === 'Sending' && (
              <>
                <div className="set-row">
                  <span>Undo send</span>
                  <select value={settings.undoSeconds} onChange={(e) => onSave({ undoSeconds: e.target.value })}>
                    {UNDO_OPTIONS.map(([v, l]) => (
                      <option key={v} value={v}>
                        {l}
                      </option>
                    ))}
                  </select>
                </div>
                <div className="set-row">
                  <span>
                    Send scheduled mail when the app is closed
                    <small>Runs a background job every minute while on.</small>
                  </span>
                  <input type="checkbox" checked={bgSender} onChange={(e) => toggleBgSender(e.target.checked)} />
                </div>
              </>
            )}
            {tab === 'Rules' && (
              <>
                <h4>Rules</h4>
                <small>Applied to new inbox mail.</small>
                {rules.length === 0 && <div className="set-empty">No rules.</div>}
                {rules.map((r) => (
                  <div key={r.id} className="set-row">
                    <span>
                      {r.field} contains "{r.contains}" → {r.action}
                    </span>
                    <button className="icon" title="Delete rule" onClick={() => saveRule(() => api.rulesDelete(r.id))}>
                      ×
                    </button>
                  </div>
                ))}
                <form className="rule-form" onSubmit={addRule}>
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
              </>
            )}
            {tab === 'Integrations' && (
              <>
                <div className="set-row">
                  <span>
                    Claude Code
                    <small>
                      {mcp === null
                        ? 'Checking…'
                        : mcp
                          ? 'Connected. Claude Code can read your mail and queue sends.'
                          : 'Let Claude Code read your mail and queue sends.'}
                    </small>
                  </span>
                  <button disabled={mcp === null} onClick={() => toggleMcp(!mcp)}>
                    {mcp ? 'Remove' : 'Add'}
                  </button>
                </div>
                <h4>Other MCP clients</h4>
                <small>Paste into the client's MCP config (Claude Desktop, Cursor…).</small>
                <pre className="mcp-config">{mcpConfig}</pre>
                <button
                  className="copy-config"
                  onClick={() => navigator.clipboard.writeText(mcpConfig).catch((e) => onError(errorMessage(e)))}
                >
                  Copy
                </button>
              </>
            )}
          </section>
        </div>
      </dialog>
    </>
  )
}
