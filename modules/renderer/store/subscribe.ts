import { Store } from 'redux'
import { shallowCompare } from '../../common/utils'
import { IpcChannel, IBackendState, IState } from '../../common/types'
import { imagineAPI } from '../../bridge/web'

function syncHdrPreviewAttribute(state: IState) {
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.hdrPreview = (state.globals.outputPreferences.hdrPreview ?? true)
      ? 'on'
      : 'off'
  }
}

export default function subscribe(store: Store<IState>) {
  let backendState: IBackendState

  syncHdrPreviewAttribute(store.getState())

  /**
   * When `IBackendState` changed, sync to backend
   */
  return store.subscribe(() => {
    const state = store.getState()
    syncHdrPreviewAttribute(state)
    const nextBackendState: IBackendState = {
      taskCount: state.tasks.length,
      aloneMode: !!state.globals.activeId,
    }

    if (!shallowCompare(backendState, nextBackendState)) {
      imagineAPI?.ipcSend(IpcChannel.SYNC, nextBackendState)
    }

    backendState = nextBackendState
  })
}
