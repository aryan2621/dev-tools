import { useCallback, useEffect, useRef, useState } from 'react'
import type { Rule, Settings } from '../../../shared/mail'
import { api } from '../api'
import { errorMessage } from '../lib'

type Props = {
  settings: Settings
  onEdit: (s: Settings) => void
  onSave: (patch: Partial<Settings>) => void
  onError: (msg: string) => void
}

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
  const [exe, setExe] = useState('')

  useEffect(() => {
    api.backgroundSender().then(setBgSender).catch((e) => onError(errorMessage(e)))
    api.appExePath().then(setExe).catch((e) => onError(errorMessage(e)))
  }, [onError])

  const toggleBgSender = (on: boolean): void => {
    api
      .setBackgroundSender(on)
      .then(() => setBgSender(on))
      .catch((e) => onError(errorMessage(e)))
  }

  const mcpCommand = `claude mcp add mailbox -- "${exe}" --mcp`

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

  return (
    <>
      <button className="settings-open" onClick={() => ref.current?.showModal()}>
        Settings
      </button>
      <dialog ref={ref} className="help-dialog settings-dialog" onClick={(e) => e.target === ref.current && ref.current.close()}>
        <section className="settings">
          <h3>Settings</h3>
          <label>
            Undo send
            <select value={settings.undoSeconds} onChange={(e) => onSave({ undoSeconds: e.target.value })}>
              {UNDO_OPTIONS.map(([v, l]) => (
                <option key={v} value={v}>
                  {l}
                </option>
              ))}
            </select>
          </label>
          <label className="checkbox">
            <input
              type="checkbox"
              checked={settings.screener === '1'}
              onChange={(e) => onSave({ screener: e.target.checked ? '1' : '0' })}
            />
            Screener for unknown senders
          </label>
          <label className="checkbox">
            <input type="checkbox" checked={bgSender} onChange={(e) => toggleBgSender(e.target.checked)} />
            Send scheduled mail when the app is closed
          </label>
          <label>
            Ollama model
            <input
              value={settings.ollamaModel}
              onChange={(e) => onEdit({ ...settings, ollamaModel: e.target.value })}
              onBlur={(e) => onSave({ ollamaModel: e.target.value.trim() })}
            />
          </label>
          <label>
            MCP server for Claude Code
            <input readOnly value={mcpCommand} onFocus={(e) => e.currentTarget.select()} />
          </label>
          <button onClick={() => navigator.clipboard.writeText(mcpCommand).catch((e) => onError(errorMessage(e)))}>
            Copy
          </button>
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
          <button className="primary" onClick={() => ref.current?.close()}>
            Done
          </button>
        </section>
      </dialog>
    </>
  )
}
