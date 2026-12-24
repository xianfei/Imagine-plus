import { defaultDropsAnimation } from '../../common/task'
import actions from '../store/actionCreaters'
import { getActiveTask, getUnsavedTaskCount } from '../store/selectors'
import store from '../store/store'
import {
  IpcChannel, IImageFile, SaveType, IUpdateInfo, IBusyChange,
} from '../../common/types'
import { showMessage } from '../components/Messager'
import * as apis from '../apis'
import __ from '../../locales'
import { confirmAnimationLoss, imagineAPI } from '../../bridge/web'

export default async function listenIpc() {
  if (!imagineAPI) {
    // eslint-disable-next-line no-console
    console.warn('window.imagineAPI is missing')
    return
  }

  imagineAPI.ipcListen(IpcChannel.SAVED, (savedIds: string[]) => {
    store.dispatch(actions.taskSaved(savedIds))
    const partial = apis.takePartialSaveAll()

    if (partial) {
      showMessage({
        message: __('save_partial', partial.savedCount, partial.runningCount),
        type: 'warning',
      })
      return
    }

    showMessage({
      message: __('save_success'),
      type: 'success',
    })
  })

  imagineAPI.ipcListen(IpcChannel.SAVE, (type: SaveType) => {
    const state = store.getState()
    const { activeId } = state.globals
    if (activeId) {
      const task = getActiveTask(state)
      if (task && task.optimized) {
        apis.fileSave([task.optimized], type)
      }
      return
    }
    apis.fileSaveAll(type)
  })

  // READY drains files queued by the OS. Register the native listener before that drain.
  await imagineAPI.ipcListen(IpcChannel.FILE_SELECTED, async (data: IImageFile[]) => {
    const { tasks, globals } = store.getState()
    const existingIds = new Set(tasks.map((task) => task.id))
    const affected = data.filter((image) => !existingIds.has(image.id) && defaultDropsAnimation(image, globals.defaultOptions))
    // Cancel keeps the original animated format while still importing the batch.
    const preserveAnimation = affected.length > 0 && !await confirmAnimationLoss(__('import_static_defaults', affected.length))
    store.dispatch(actions.taskAdd(data, preserveAnimation))
  })

  imagineAPI.ipcListen(IpcChannel.APP_UPDATE, (data: IUpdateInfo) => {
    store.dispatch(actions.appUpdateInfo(data))
  })

  imagineAPI.ipcListen(IpcChannel.BUSY_CHANGE, (data: IBusyChange) => {
    store.dispatch(actions.busyChange(data))
  })

  await imagineAPI.confirmBeforeClose?.(() => {
    const count = getUnsavedTaskCount(store.getState())
    return count ? __('unsaved_close_confirm', count) : undefined
  })
}
