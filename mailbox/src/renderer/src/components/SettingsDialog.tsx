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

const TABS = ['General', 'Signatures', 'Sending', 'Rules', 'AI', 'Integrations', 'Shortcuts'] as const
type Tab = (typeof TABS)[number]

const SHORTCUTS = [
  ['j / k, ↓ / ↑', 'Next / previous conversation'],
  ['Enter', 'Open conversation'],
  ['e', 'Archive'],
  ['s', 'Star / unstar'],
  ['#', 'Move to Trash'],
  ['r', 'Reply'],
  ['u', 'Mark unread'],
  ['c', 'Compose'],
  ['/ or ⌘K', 'Search'],
  ['Esc', 'Close reader / clear selection']
]

const UNDO_OPTIONS = [
  ['0', 'Off'],
  ['5', '5 seconds'],
  ['10', '10 seconds'],
  ['20', '20 seconds'],
  ['30', '30 seconds']
]

const RULE_FIELDS: [Rule['field'], string][] = [
  ['from', 'From'],
  ['subject', 'Subject'],
  ['text', 'Body'],
  ['has_attachment', 'Has attachment'],
  ['list', 'Mailing list'],
  ['label', 'Label']
]

const SIMPLE_ACTIONS = [
  ['archive', 'Archive'],
  ['read', 'Mark read'],
  ['star', 'Star'],
  ['trash', 'Trash'],
  ['spam', 'Spam']
]

const AI_PROVIDERS = [
  ['ollama', 'Ollama (local)'],
  ['claude', 'Claude'],
  ['openai', 'OpenAI']
]

const AI_MODEL_DEFAULTS: Record<string, string> = { claude: 'claude-opus-5-5', openai: 'gpt-4o-mini' }

export default function SettingsDialog({ settings, onEdit, onSave, onError }: Props): React.JSX.Element {
  const ref = useRef<HTMLDialogElement>(null)
  const [rules, setRules] = useState<Rule[]>([])
  const [bgSender, setBgSender] = useState(false)
  const [mcp, setMcp] = useState<boolean | null>(null)
  const [exe, setExe] = useState('')
  const [labels, setLabels] = useState<string[]>([])
  const [ruleField, setRuleField] = useState<Rule['field']>('from')
  const [ruleAction, setRuleAction] = useState('archive')
  const [ranCount, setRanCount] = useState<number | null>(null)
  const [keySaved, setKeySaved] = useState(false)
  const [apiKey, setApiKey] = useState('')
  const [sigs, setSigs] = useState<{ account: Account; text: string }[]>([])

  const refresh = useCallback(() => {
    api
      .listAccounts()
      .then((accs) => Promise.all(accs.map(async (account) => ({ account, text: await api.signature(account.id) }))))
      .then(setSigs)
      .catch((e) => onError(errorMessage(e)))
    api.backgroundSender().then(setBgSender).catch((e) => onError(errorMessage(e)))
    api.appExePath().then(setExe).catch((e) => onError(errorMessage(e)))
    api.mcpRegistered().then(setMcp).catch((e) => onError(errorMessage(e)))
    api.labels(null).then(setLabels).catch((e) => onError(errorMessage(e)))
  }, [onError])

  useEffect(refresh, [refresh])

  const cloudProvider = settings.aiProvider !== 'ollama'

  useEffect(() => {
    setApiKey('')
    setKeySaved(false)
    if (cloudProvider) api.aiKeyStatus(settings.aiProvider).then(setKeySaved).catch((e) => onError(errorMessage(e)))
  }, [settings.aiProvider, cloudProvider, onError])

  const saveKey = (): void => {
    api
      .aiKeySet(settings.aiProvider, apiKey.trim())
      .then(() => api.aiKeyStatus(settings.aiProvider))
      .then((saved) => {
        setKeySaved(saved)
        setApiKey('')
      })
      .catch((e) => onError(errorMessage(e)))
  }

  const runRulesNow = (): void => {
    setRanCount(null)
    api.rulesRunAll().then(setRanCount).catch((e) => onError(errorMessage(e)))
  }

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
    const action = String(f.get('action'))
    const detail = action === 'label' || action === 'snooze' ? `${action}:${String(f.get('detail'))}` : action
    saveRule(() => api.rulesAdd(ruleField, String(f.get('contains') ?? ''), detail)).then(() => form.reset())
  }

  const [tab, setTab] = useState<Tab>('General')

  return (
    <>
      <button className="settings-open" onClick={() => {
          refresh()
          ref.current?.showModal()
        }}>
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
                  <span>Download all mail</span>
                  <input
                    type="checkbox"
                    checked={settings.downloadAll === '1'}
                    onChange={(e) => onSave({ downloadAll: e.target.checked ? '1' : '0' })}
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
                      {r.field}
                      {r.contains && ` "${r.contains}"`} → {r.action}
                    </span>
                    <button className="icon" title="Delete rule" onClick={() => saveRule(() => api.rulesDelete(r.id))}>
                      ×
                    </button>
                  </div>
                ))}
                <form className="rule-form" onSubmit={addRule}>
                  <span>If</span>
                  <select aria-label="Field" value={ruleField} onChange={(e) => setRuleField(e.target.value as Rule['field'])}>
                    {RULE_FIELDS.map(([v, l]) => (
                      <option key={v} value={v}>
                        {l}
                      </option>
                    ))}
                  </select>
                  {ruleField !== 'has_attachment' && (
                    <input name="contains" aria-label="Contains" placeholder="contains…" required={ruleField !== 'list'} />
                  )}
                  <span>then</span>
                  <select name="action" aria-label="Action" value={ruleAction} onChange={(e) => setRuleAction(e.target.value)}>
                    {SIMPLE_ACTIONS.map(([v, l]) => (
                      <option key={v} value={v}>
                        {l}
                      </option>
                    ))}
                    <option value="label">Add label</option>
                    <option value="snooze">Snooze</option>
                  </select>
                  {ruleAction === 'label' && (
                    <select name="detail" aria-label="Label" required>
                      {labels.map((l) => (
                        <option key={l} value={l}>
                          {l}
                        </option>
                      ))}
                    </select>
                  )}
                  {ruleAction === 'snooze' && (
                    <input name="detail" type="number" min="1" defaultValue="4" aria-label="Hours" title="Hours" required />
                  )}
                  <button>Add</button>
                </form>
                <div className="set-row">
                  <span>
                    Run on existing mail
                    {ranCount !== null && <small>{ranCount} action{ranCount === 1 ? '' : 's'} applied.</small>}
                  </span>
                  <button onClick={runRulesNow}>Run now</button>
                </div>
              </>
            )}
            {tab === 'AI' && (
              <>
                <div className="set-row">
                  <span>Provider</span>
                  <select value={settings.aiProvider} onChange={(e) => onSave({ aiProvider: e.target.value, aiModel: '' })}>
                    {AI_PROVIDERS.map(([v, l]) => (
                      <option key={v} value={v}>
                        {l}
                      </option>
                    ))}
                  </select>
                </div>
                <div className="set-row">
                  <span>Model</span>
                  {cloudProvider ? (
                    <input
                      value={settings.aiModel}
                      placeholder={AI_MODEL_DEFAULTS[settings.aiProvider]}
                      onChange={(e) => onEdit({ ...settings, aiModel: e.target.value })}
                      onBlur={(e) => onSave({ aiModel: e.target.value.trim() })}
                    />
                  ) : (
                    <input
                      value={settings.ollamaModel}
                      onChange={(e) => onEdit({ ...settings, ollamaModel: e.target.value })}
                      onBlur={(e) => onSave({ ollamaModel: e.target.value.trim() })}
                    />
                  )}
                </div>
                {cloudProvider && (
                  <div className="set-row">
                    <span>
                      API key
                      <small>{keySaved ? 'Saved ✓' : 'Stored in the macOS Keychain.'}</small>
                    </span>
                    <input
                      type="password"
                      value={apiKey}
                      placeholder={keySaved ? '••••••••' : 'Paste key'}
                      onChange={(e) => setApiKey(e.target.value)}
                    />
                    <button disabled={!apiKey.trim()} onClick={saveKey}>
                      Save
                    </button>
                  </div>
                )}
              </>
            )}
            {tab === 'Shortcuts' &&
              SHORTCUTS.map(([keys, what]) => (
                <div key={keys} className="set-row">
                  <span>{what}</span>
                  <kbd>{keys}</kbd>
                </div>
              ))}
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
