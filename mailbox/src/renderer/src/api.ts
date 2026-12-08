import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Account, AiKind, Draft, Invite, MessageRow, MoveTarget, PendingSend, Rule, Settings, Template, View } from '../../shared/mail'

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
  loadOlder: (accountId: number | null) => invoke<number>('mail_load_older', { accountId }),
  listThreads: (accountId: number | null, view: View = 'inbox') => invoke<MessageRow[]>('mail_list', { accountId, view }),
  labels: (accountId: number | null) => invoke<string[]>('labels_list', { accountId }),
  star: (accountId: number, threadId: string, on: boolean) => invoke<void>('mail_star', { accountId, threadId, on }),
  pin: (accountId: number, threadId: string, on: boolean) => invoke<void>('mail_pin', { accountId, threadId, on }),
  label: (accountId: number, threadId: string, label: string, add: boolean) =>
    invoke<void>('mail_label', { accountId, threadId, label, add }),
  move: (accountId: number, threadId: string, target: MoveTarget) =>
    invoke<void>('mail_move', { accountId, threadId, target }),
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
  outboxList: () => invoke<PendingSend[]>('outbox_list'),
  backgroundSender: () => invoke<boolean>('background_sender_get'),
  setBackgroundSender: (on: boolean) => invoke<void>('background_sender_set', { on }),
  appExePath: () => invoke<string>('app_exe_path'),
  mcpRegistered: () => invoke<boolean>('mcp_registered'),
  setMcpRegistered: (on: boolean) => invoke<void>('mcp_register', { on }),
  runAi: (reqId: string, kind: AiKind, accountId: number, threadId: string) =>
    invoke<void>('ai_run', { reqId, kind, accountId, threadId }),
  listTemplates: () => invoke<Template[]>('templates_list'),
  saveTemplate: (name: string, subject: string, text: string) =>
    invoke<Template>('templates_save', { name, subject, text }),
  deleteTemplate: (id: number) => invoke<void>('templates_delete', { id }),
  inviteParse: (id: number) => invoke<Invite>('invite_parse', { id }),
  inviteRespond: (id: number, accept: boolean) => invoke<number>('invite_respond', { id, accept }),
  rulesList: () => invoke<Rule[]>('rules_list'),
  rulesAdd: (field: Rule['field'], contains: string, action: string) =>
    invoke<void>('rules_add', { field, contains, action }),
  rulesDelete: (id: number) => invoke<void>('rules_delete', { id }),
  rulesRunAll: () => invoke<number>('rules_run_all'),
  aiKeySet: (provider: string, key: string) => invoke<void>('ai_key_set', { provider, key }),
  aiKeyStatus: (provider: string) => invoke<boolean>('ai_key_status', { provider }),
  senderDecide: (email: string, decision: 'allow' | 'block') =>
    invoke<void>('sender_decide', { email, decision }),
  screenerList: (accountId: number | null) => invoke<MessageRow[]>('screener_list', { accountId }),
  draftSave: (draft: Draft, replaces: string | null) => invoke<string>('draft_save', { draft, replaces }),
  draftDelete: (accountId: number, messageId: string) => invoke<void>('draft_delete', { accountId, messageId }),
  draftOpen: (id: number) => invoke<Draft>('draft_open', { id }),
  archiveReplied: (accountId: number, inReplyTo: string) => invoke<void>('mail_archive_replied', { accountId, inReplyTo }),
  signature: (accountId: number) => invoke<string>('signature_get', { accountId }),
  setSignature: (accountId: number, text: string) => invoke<void>('signature_set', { accountId, text }),
  imageSenderAllowed: (email: string) => invoke<boolean>('image_sender_allowed', { email }),
  allowImageSender: (email: string) => invoke<void>('image_sender_allow', { email }),
  unsubscribe: (id: number) => invoke<'done' | { open: string }>('mail_unsubscribe', { id }),
  markAllRead: (accountId: number | null, view: View) => invoke<void>('mail_mark_all_read', { accountId, view }),
  saveAttachment: (id: number, index: number) => invoke<string>('mail_attachment_save', { id, index }),
  onMailChanged: (fn: () => void) => on<null>('mail:changed', () => fn()),
  onAiChunk: (fn: (reqId: string, text: string) => void) =>
    on<{ reqId: string; text: string }>('ai:chunk', (p) => fn(p.reqId, p.text)),
  onToast: (fn: (msg: string) => void) => on<string>('toast', fn)
}
