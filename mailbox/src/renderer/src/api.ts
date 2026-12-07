import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Account, AiKind, Draft, MessageRow, Rule, Settings } from '../../shared/mail'

function on<T>(event: string, fn: (payload: T) => void): () => void {
  const unlisten = listen<T>(event, (e) => fn(e.payload))
  return () => {
    unlisten.then((off) => off())
  }
}

export const api = {
  listAccounts: () => invoke<Account[]>('accounts_list'),
  syncingAccounts: () => invoke<number[]>('accounts_syncing'),
  addAccount: (email: string, pass: string, name: string) =>
    invoke<Account>('accounts_add', { email, pass, name }),
  removeAccount: (id: number) => invoke<void>('accounts_remove', { id }),
  getSettings: () => invoke<Settings>('settings_get'),
  setSettings: (s: Partial<Settings>) => invoke<void>('settings_set', { s }),
  listThreads: (accountId: number | null) => invoke<MessageRow[]>('mail_list', { accountId }),
  thread: (accountId: number, threadId: string) =>
    invoke<MessageRow[]>('mail_thread', { accountId, threadId }),
  setSeen: (id: number, seen: boolean) => invoke<void>('mail_set_seen', { id, seen }),
  archive: (accountId: number, threadId: string) =>
    invoke<void>('mail_archive', { accountId, threadId }),
  snooze: (accountId: number, threadId: string, until: number | null) =>
    invoke<void>('mail_snooze', { accountId, threadId, until }),
  search: (q: string) => invoke<MessageRow[]>('mail_search', { q }),
  send: (draft: Draft, sendAt: number | null) =>
    invoke<{ id: number; sendAt: number }>('mail_send', { draft, sendAt }),
  cancelSend: (id: number) => invoke<boolean>('mail_cancel_send', { id }),
  runAi: (reqId: string, kind: AiKind, accountId: number, threadId: string) =>
    invoke<void>('ai_run', { reqId, kind, accountId, threadId }),
  rulesList: () => invoke<Rule[]>('rules_list'),
  rulesAdd: (field: Rule['field'], contains: string, action: Rule['action']) =>
    invoke<void>('rules_add', { field, contains, action }),
  rulesDelete: (id: number) => invoke<void>('rules_delete', { id }),
  senderDecide: (email: string, decision: 'allow' | 'block') =>
    invoke<void>('sender_decide', { email, decision }),
  screenerList: (accountId: number | null) => invoke<MessageRow[]>('screener_list', { accountId }),
  unsubscribe: (id: number) => invoke<'done' | { open: string }>('mail_unsubscribe', { id }),
  onMailChanged: (fn: () => void) => on<null>('mail:changed', () => fn()),
  onAiChunk: (fn: (reqId: string, text: string) => void) =>
    on<{ reqId: string; text: string }>('ai:chunk', (p) => fn(p.reqId, p.text)),
  onToast: (fn: (msg: string) => void) => on<string>('toast', fn)
}
