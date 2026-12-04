// Tauri bridge: constructs window.buddy and window.api with the exact same
// shapes as the Electron preload (src/preload/index.ts + buddy-api.ts in the
// original project), backed by Tauri invoke()/listen() instead of ipcRenderer.
//
// Command naming convention (implemented by the Rust backend):
//   buddy:xxx IPC channel  ->  snake_case command buddy_xxx
//   args are passed as a single object with camelCase keys matching the
//   original positional argument names.

import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { open as openDialog } from '@tauri-apps/plugin-dialog'
import { openPath, openUrl } from '@tauri-apps/plugin-opener'
import { currentLanguage, translate } from './i18n'
import type {
  AcpModelList,
  AttachmentMeta,
  BootstrapResponse,
  CountdownInput,
  CreateTaskInput,
  CreateTaskResult,
  Event,
  GitCommitPushResult,
  GitPushAvailability,
  GitPushResult,
  GlobalAcpAdaptersStatus,
  GlobalSettings,
  InstructionQueueItem,
  ModelCatalogUpdate,
  ModelListContext,
  RoundEventSummary,
  SendMessageInput,
  StartTaskInput,
  Task,
  TaskDetail,
  TaskEventEnvelope,
  TaskSettings,
  TaskStats,
  TestLauncherResult
} from '../shared/types'
import type {
  AgentConfiguration,
  AgentInventorySnapshot,
  AgentUpdateJob,
  AgentUpdateSnapshot,
  LocalAgent
} from '../shared/agents'
import type {
  LibraryBatchResult,
  LibraryOpResult,
  LibrarySnapshot
} from '../shared/library'

const subscribe = <T>(channel: string, callback: (payload: T) => void): (() => void) => {
  const unlisten = listen<T>(channel, (event) => callback(event.payload))
  return () => { unlisten.then((fn) => fn()) }
}

const buddy = {
  getAgentInventory: (): Promise<AgentInventorySnapshot> =>
    invoke<AgentInventorySnapshot>('buddy_get_agent_inventory'),
  refreshLocalAgents: (mode: 'all' | 'scan' | 'updates' = 'all'): Promise<AgentInventorySnapshot> =>
    invoke<AgentInventorySnapshot>('buddy_refresh_local_agents', { mode }),
  getAgentUpdateState: (): Promise<AgentUpdateSnapshot> =>
    invoke<AgentUpdateSnapshot>('buddy_get_agent_update_state'),
  startAgentUpdates: (ids: string[], requestId: string): Promise<AgentUpdateSnapshot> =>
    invoke<AgentUpdateSnapshot>('buddy_start_agent_updates', { ids, requestId }),
  onAgentInventory: (callback: (state: AgentInventorySnapshot) => void): (() => void) =>
    subscribe('buddy:agent-inventory', callback),
  onAgentUpdate: (callback: (state: AgentUpdateSnapshot) => void): (() => void) =>
    subscribe('buddy:agent-update', callback),
  onModelCatalog: (callback: (update: ModelCatalogUpdate) => void): (() => void) =>
    subscribe('buddy:model-catalog', callback),
  onOpenAgentUpdates: (callback: () => void): (() => void) =>
    subscribe('buddy:open-agents', callback),
  listCliModels: (id: string, context?: ModelListContext): Promise<AcpModelList> =>
    invoke<AcpModelList>('buddy_list_cli_models', { id, context }),
  listLocalAgents: (force = false): Promise<LocalAgent[]> =>
    invoke<LocalAgent[]>('buddy_list_local_agents', { force }),
  configureAgent: (id: string, config: AgentConfiguration): Promise<void> =>
    invoke<void>('buddy_configure_agent', { id, config }),
  probeLocalAgent: (id: string): Promise<LocalAgent> =>
    invoke<LocalAgent>('buddy_probe_local_agent', { id }),
  checkAgentUpdates: (force = false): Promise<LocalAgent[]> =>
    invoke<LocalAgent[]>('buddy_check_agent_updates', { force }),
  updateLocalAgents: (ids: string[]): Promise<AgentUpdateJob[]> =>
    invoke<AgentUpdateJob[]>('buddy_update_local_agents', { ids }),
  getAgentUpdateJobs: (): Promise<AgentUpdateJob[]> =>
    invoke<AgentUpdateJob[]>('buddy_get_agent_update_jobs'),
  cancelAgentUpdates: (): Promise<void> =>
    invoke<void>('buddy_cancel_agent_updates'),

  getLibrarySnapshot: (force = false): Promise<LibrarySnapshot> =>
    invoke<LibrarySnapshot>('buddy_get_library_snapshot', { force }),
  refreshLibrary: (force = false): Promise<LibrarySnapshot> =>
    invoke<LibrarySnapshot>('buddy_refresh_library', { force }),
  importLibrarySkills: (discoveryIds: string[]): Promise<LibraryBatchResult> =>
    invoke<LibraryBatchResult>('buddy_import_library_skills', { discoveryIds }),
  setLibrarySkillAssignment: (skillId: string, targetId: string, enabled: boolean): Promise<LibraryOpResult> =>
    invoke<LibraryOpResult>('buddy_set_library_skill_assignment', { skillId, targetId, enabled }),
  ejectLibraryServer: (serverId: string): Promise<LibraryOpResult> =>
    invoke<LibraryOpResult>('buddy_eject_library_server', { serverId }),
  ejectLibrarySkill: (skillId: string): Promise<LibraryOpResult> =>
    invoke<LibraryOpResult>('buddy_eject_library_skill', { skillId }),
  addLibraryServer: (name: string, raw: Record<string, unknown>): Promise<LibraryOpResult> =>
    invoke<LibraryOpResult>('buddy_add_library_server', { name, raw }),
  importLibraryServers: (discoveryIds: string[]): Promise<LibraryBatchResult> =>
    invoke<LibraryBatchResult>('buddy_import_library_servers', { discoveryIds }),
  setLibraryServerAssignment: (serverId: string, targetId: string, enabled: boolean): Promise<LibraryOpResult> =>
    invoke<LibraryOpResult>('buddy_set_library_server_assignment', { serverId, targetId, enabled }),
  openLibraryAuthGuidance: (targetId: string, serverName: string): Promise<{ title: string; steps: string[] }> =>
    invoke<{ title: string; steps: string[] }>('buddy_open_library_auth_guidance', { targetId, serverName }),
  openLibraryDir: (): Promise<string> =>
    invoke<string>('buddy_open_library_dir'),
  openLibraryBackupsDir: (): Promise<string> =>
    invoke<string>('buddy_open_library_backups_dir'),
  ensureLibraryAcpHome: (agentId: string): Promise<{ home: string; notes: string[] }> =>
    invoke<{ home: string; notes: string[] }>('buddy_ensure_library_acp_home', { agentId }),

  cliInstallStatus: (): Promise<import('../shared/types').CliInstallStatus> =>
    invoke<import('../shared/types').CliInstallStatus>('buddy_cli_install_status'),
  cliInstall: (): Promise<import('../shared/types').CliInstallStatus> =>
    invoke<import('../shared/types').CliInstallStatus>('buddy_cli_install'),
  cliUninstall: (): Promise<import('../shared/types').CliInstallStatus> =>
    invoke<import('../shared/types').CliInstallStatus>('buddy_cli_uninstall'),
  checkHealth: (): Promise<boolean> =>
    invoke<boolean>('buddy_check_health'),
  bootstrap: (): Promise<BootstrapResponse> =>
    invoke<BootstrapResponse>('buddy_bootstrap'),
  getTasks: (): Promise<Task[]> =>
    invoke<Task[]>('buddy_get_tasks'),
  getTaskDetail: (taskId: string, workspaceKey?: string): Promise<TaskDetail> =>
    invoke<TaskDetail>('buddy_get_task_detail', { taskId, workspaceKey }),
  createTask: (input: CreateTaskInput): Promise<CreateTaskResult> =>
    invoke<CreateTaskResult>('buddy_create_task', { input }),
  deleteTask: (taskId: string, workspaceKey?: string): Promise<void> =>
    invoke<void>('buddy_delete_task', { taskId, workspaceKey }),
  startTask: (taskId: string, input: StartTaskInput): Promise<void> =>
    invoke<void>('buddy_start_task', { taskId, input }),
  sendMessage: (taskId: string, input: SendMessageInput): Promise<void> =>
    invoke<void>('buddy_send_message', { taskId, input }),
  skipCountdown: (taskId: string, input: CountdownInput): Promise<void> =>
    invoke<void>('buddy_skip_countdown', { taskId, input }),
  pauseCountdown: (taskId: string, input: CountdownInput): Promise<void> =>
    invoke<void>('buddy_pause_countdown', { taskId, input }),
  interrupt: (taskId: string, workspaceKey?: string): Promise<void> =>
    invoke<void>('buddy_interrupt', { taskId, workspaceKey }),
  cancelTask: (taskId: string, workspaceKey?: string): Promise<void> =>
    invoke<void>('buddy_cancel_task', { taskId, workspaceKey }),
  enqueueInstruction: (taskId: string, workspaceKey: string, content: string, attachments?: AttachmentMeta[]): Promise<InstructionQueueItem> =>
    invoke<InstructionQueueItem>('buddy_enqueue_instruction', { taskId, workspaceKey, content, attachments }),
  dequeueInstruction: (taskId: string, workspaceKey: string, itemId: string): Promise<void> =>
    invoke<void>('buddy_dequeue_instruction', { taskId, workspaceKey, itemId }),
  clearInstructionQueue: (taskId: string, workspaceKey: string): Promise<void> =>
    invoke<void>('buddy_clear_instruction_queue', { taskId, workspaceKey }),
  interruptAndInsert: (taskId: string, workspaceKey: string, queueItemId: string): Promise<void> =>
    invoke<void>('buddy_interrupt_and_insert', { taskId, workspaceKey, queueItemId }),
  getEvents: (taskId: string, since: number, workspaceKey?: string): Promise<{ events: Event[] }> =>
    invoke<{ events: Event[] }>('buddy_get_events', { taskId, since, workspaceKey }),
  getRoundEvents: (taskId: string, runId: string, workspaceKey?: string, actor?: string): Promise<RoundEventSummary | null> =>
    invoke<RoundEventSummary | null>('buddy_get_round_events', { taskId, runId, workspaceKey, actor }),
  getTaskStats: (taskId: string, workspaceKey?: string): Promise<TaskStats | null> =>
    invoke<TaskStats | null>('buddy_get_task_stats', { taskId, workspaceKey }),
  updateGlobalSettings: (settings: GlobalSettings): Promise<GlobalSettings> =>
    invoke<GlobalSettings>('buddy_update_global_settings', { settings }),
  gitStatus: (repoRoot: string): Promise<unknown> =>
    invoke<unknown>('buddy_git_status', { repoRoot }),
  gitStageAll: (repoRoot: string): Promise<void> =>
    invoke<void>('buddy_git_stage_all', { repoRoot }),
  gitStageFiles: (repoRoot: string, paths: string[]): Promise<void> =>
    invoke<void>('buddy_git_stage_files', { repoRoot, paths }),
  gitCommitAndPush: (repoRoot: string, message: string, remote: string, push?: boolean): Promise<GitCommitPushResult> =>
    invoke<GitCommitPushResult>('buddy_git_commit_and_push', { repoRoot, message, remote, push }),
  gitDiffForCommitMessage: (repoRoot: string, paths?: string[]): Promise<string> =>
    invoke<string>('buddy_git_diff_for_commit_message', { repoRoot, paths }),
  gitFileDiff: (repoRoot: string, filePath: string): Promise<string> =>
    invoke<string>('buddy_git_file_diff', { repoRoot, filePath }),
  gitBranches: (repoRoot: string): Promise<string[]> =>
    invoke<string[]>('buddy_git_branches', { repoRoot }),
  gitCheckout: (repoRoot: string, branch: string): Promise<void> =>
    invoke<void>('buddy_git_checkout', { repoRoot, branch }),
  gitCreateBranch: (repoRoot: string, branch: string): Promise<void> =>
    invoke<void>('buddy_git_create_branch', { repoRoot, branch }),
  gitPushAvailability: (repoRoot: string, remote: string): Promise<GitPushAvailability> =>
    invoke<GitPushAvailability>('buddy_git_push_availability', { repoRoot, remote }),
  gitPush: (repoRoot: string, remote: string): Promise<GitPushResult> =>
    invoke<GitPushResult>('buddy_git_push', { repoRoot, remote }),
  generateCommitMessage: (input: { repoRoot: string; actor: string; model?: string; lang?: string; paths: string[]; taskSettings?: TaskSettings | null }): Promise<{ message: string }> =>
    invoke<{ message: string }>('buddy_generate_commit_message', { input }),
  cancelGenerateCommitMessage: (): Promise<void> =>
    invoke<void>('buddy_cancel_generate_commit_message'),
  testLauncher: (actor: string, command: string, env?: Record<string, string>, protocol?: 'cli' | 'acp', args?: string[]): Promise<TestLauncherResult> =>
    invoke<TestLauncherResult>('buddy_test_launcher', { actor, command, env, protocol, args }),
  detectActorModels: (): Promise<Record<string, string | undefined>> =>
    invoke<Record<string, string | undefined>>('buddy_detect_actor_models'),
  listAcpModels: (actor: string, cwd?: string, context?: ModelListContext): Promise<AcpModelList> =>
    invoke<AcpModelList>('buddy_list_acp_models', { actor, cwd, context }),
  updateTaskText: (taskId: string, workspaceKey: string, taskText: string): Promise<void> =>
    invoke<void>('buddy_update_task_text', { taskId, workspaceKey, taskText }),
  updateTaskLauncherModel: (taskId: string, workspaceKey: string, actor: string, model: string): Promise<TaskSettings> =>
    invoke<TaskSettings>('buddy_update_task_launcher_model', { taskId, workspaceKey, actor, model }),
  checkAcpGlobalAdapters: (): Promise<GlobalAcpAdaptersStatus> =>
    invoke<GlobalAcpAdaptersStatus>('buddy_check_acp_global_adapters'),
  onTaskEvent: (callback: (payload: TaskEventEnvelope) => void): (() => void) => {
    // Electron callbacks received (event, payload); here the callback gets just the payload.
    const unlisten = listen<TaskEventEnvelope>('buddy:event', (event) => callback(event.payload))
    return () => { unlisten.then((fn) => fn()) }
  }
}

const api = {
  selectDirectory: async (defaultPath?: string): Promise<string | null> => {
    const title = translate(currentLanguage(), 'dialog.selectWorkspace.title')
    const selected = await openDialog({ directory: true, canCreateDirectories: true, defaultPath, title })
    return typeof selected === 'string' ? selected : null
  },
  openInFinder: (path: string): Promise<void> =>
    openPath(path),
  openPath: (filePath: string): Promise<void> =>
    openPath(filePath),
  openExternal: (url: string): Promise<void> =>
    openUrl(url),
  onFullScreenChange: (callback: (isFullScreen: boolean) => void): (() => void) => {
    const unlisten = listen<boolean>('window:fullScreenChange', (event) => callback(event.payload))
    return () => { unlisten.then((fn) => fn()) }
  },
  onMenuAction: (callback: (action: string) => void): (() => void) => {
    const unlisten = listen<string>('menu:action', (event) => callback(event.payload))
    return () => { unlisten.then((fn) => fn()) }
  },
  isFullScreen: (): Promise<boolean> =>
    getCurrentWindow().isFullscreen(),
  updateMenuLanguage: (lang: string): void => {
    void invoke('update_menu_language', { lang })
  },
  readClipboardFilePaths: (): Promise<Array<{ path: string; size: number }>> =>
    invoke<Array<{ path: string; size: number }>>('read_clipboard_file_paths'),
  saveAttachmentBuffer: (taskId: string, workspaceKey: string, name: string, bufferBase64: string): Promise<string> =>
    invoke<string>('save_attachment_buffer', { taskId, workspaceKey, name, bufferBase64 }),
  readFileAsDataURL: (filePath: string, mimeType: string): Promise<string> =>
    invoke<string>('read_file_as_data_url', { filePath, mimeType }),
  checkForUpdates: (): Promise<{ error?: string } | void> =>
    invoke('updater_check').then(() => undefined).catch((e) => ({ error: String(e) })),
  downloadUpdate: (): Promise<{ error?: string } | void> =>
    invoke('updater_download').then(() => undefined).catch((e) => ({ error: String(e) })),
  installUpdate: (): Promise<{ error?: string } | void> =>
    invoke('updater_install').then(() => undefined).catch((e) => ({ error: String(e) })),
  dismissUpdateError: (): void => {
    void invoke('updater_dismiss_error')
  },
  onUpdaterEvent: (callback: (event: unknown) => void): (() => void) => {
    const unlisten = listen<unknown>('updater:event', (event) => callback(event.payload))
    return () => { unlisten.then((fn) => fn()) }
  }
}

window.buddy = buddy
window.api = api

// Open external links in the system browser instead of navigating the webview
// (which would strand the user with no way back). Delegate from document so it
// covers links inside markdown HTML injected via dangerouslySetInnerHTML.
// Same-origin http(s) links (e.g. '#anchor' or relative links resolved against
// the webview origin) are left alone so in-app navigation still works.
function handleExternalLinkClick(event: MouseEvent): void {
  if (event.defaultPrevented || event.button !== 0) return
  const anchor = (event.target as Element | null)?.closest?.('a[href]')
  if (!(anchor instanceof HTMLAnchorElement)) return
  let url: URL
  try {
    url = new URL(anchor.href)
  } catch {
    return
  }
  const isExternal =
    url.protocol === 'mailto:' ||
    ((url.protocol === 'http:' || url.protocol === 'https:') && url.origin !== window.location.origin)
  if (!isExternal) return
  event.preventDefault()
  event.stopPropagation()
  // Requires opener:allow-default-urls (or a matching URL scope) in
  // capabilities, otherwise openUrl rejects at runtime — log so a silent
  // no-op never goes unnoticed again.
  void openUrl(url.toString()).catch((err: unknown) => {
    console.error('[buddy] failed to open external link:', url.toString(), err)
  })
}
document.addEventListener('click', handleExternalLinkClick, true)

export type Api = typeof api
export type BuddyApi = typeof buddy
