import { Reducer } from 'redux'
import { handleActions, Action } from 'redux-actions'
import * as storage from './storage'
import {
  IImageFile,
  IOutputPreferences,
  usesPalette,
  IOptimizeOptions,
  ITaskItem,
  TaskStatus,
  IUpdateInfo,
  SupportedExt,
  IState,
  IGlobals,
  IResizeOptions,
  ResizeMode,
  BusyKind,
  IBusyChange,
} from '../../common/types'
import {
  ACTIONS,
  IDefaultOptionsPayload,
} from './actions'
import { defaultDropsAnimation, isTaskSizeIncreased } from '../../common/task'

type Tasks = ITaskItem[]

export const createOptimizeOptions = (ext: SupportedExt) => {
  const optimizeOptions: IOptimizeOptions = {
    exportExt: ext,
  }

  switch (ext) {
    case SupportedExt.jpg:
    case SupportedExt.webp:
    case SupportedExt.heic:
      Object.assign(optimizeOptions, {
        quality: 80,
      })
      break

    case SupportedExt.avif:
      Object.assign(optimizeOptions, {
        quality: 70,
      })
      break

    case SupportedExt.gif:
    case SupportedExt.png:
      Object.assign(optimizeOptions, {
        color: 128,
      })
      break

    case SupportedExt.bmp:
      Object.assign(optimizeOptions, {
        exportExt: SupportedExt.jpg,
        quality: 80,
      })
      break

    case SupportedExt.pdf:
      Object.assign(optimizeOptions, {
        exportExt: SupportedExt.png,
        color: 128,
      })
      break

    case SupportedExt.raw:
      Object.assign(optimizeOptions, {
        exportExt: SupportedExt.jpg,
        quality: 80,
      })
      break

    default:
  }

  return optimizeOptions
}

const savedOptions = storage.getOptions()
const { defaultOptions: savedDefaultOptions, ...otherSavedOptions } = savedOptions || {}

function updateTaskList(state: IState, updater: (task: Tasks) => Tasks): IState {
  return {
    ...state,
    tasks: updater(state.tasks),
  }
}

function updateTaskItem(state: IState, id: string, partial: Partial<ITaskItem>): IState {
  return updateTaskList(state, (tasks) => {
    const index = tasks.findIndex((task) => task.id === id)
    if (index === -1) return tasks
    return [
      ...tasks.slice(0, index),
      {
        ...tasks[index],
        ...partial,
      },
      ...tasks.slice(index + 1),
    ]
  })
}

function updateGlobals(state: IState, updater: (globals: IGlobals) => IGlobals): IState {
  return {
    ...state,
    globals: updater(state.globals),
  }
}

function updateGlobalsPartial(state: IState, updater: Partial<IGlobals>): IState {
  return updateGlobals(state, (globals) => ({
    ...globals,
    ...updater,
  }))
}

function supportsHdr(image: IImageFile) {
  return image.isHdr || image.ext === SupportedExt.raw
}

function getInitialTaskOptions(globals: IGlobals, image: IImageFile, target?: SupportedExt) {
  const source = image.ext
  const { defaultOptions, outputPreferences, resizeOptions } = globals
  const exportExt = target ?? defaultOptions[source]?.exportExt ?? source
  const options = { ...(defaultOptions[exportExt] || createOptimizeOptions(exportExt)), exportExt }
  const value = outputPreferences.qualityMatrix[source]?.[exportExt]
  if (outputPreferences.matrixEnabled && value !== undefined) {
    if (usesPalette(exportExt)) options.color = value
    else options.quality = value
  }
  if (supportsHdr(image) && outputPreferences.vividHdr) options.vividHdr = true
  if (resizeOptions.enabled) options.resize = resizeOptions
  if (source === SupportedExt.pdf) {
    options.pdfDpi = outputPreferences.pdfDpi ?? 150
    options.pdfWhiteBg = outputPreferences.pdfWhiteBg ?? true
  }
  return options
}

export default handleActions<IState, any>({
  [ACTIONS.TASK_ADD](state, action: Action<IImageFile[]> & { meta?: { preserveAnimation: boolean } }) {
    const existingIds = new Set(state.tasks.map((task) => task.id))
    const added = action.payload.filter((image) => !existingIds.has(image.id)).map<ITaskItem>((image) => {
      const keepFormat = action.meta?.preserveAnimation && defaultDropsAnimation(image, state.globals.defaultOptions)
      return {
        id: image.id,
        image,
        options: getInitialTaskOptions(state.globals, image, keepFormat ? image.ext : undefined),
        status: TaskStatus.PENDING,
        saved: false,
      }
    })
    return updateTaskList(state, (tasks) => [...tasks, ...added])
  },

  [ACTIONS.TASK_DELETE](state, action: Action<string[]>) {
    return updateTaskList(state, (tasks) => tasks.filter((task) => !action.payload.some((id) => id === task.id)))
  },

  [ACTIONS.TASK_CLEAR](state) {
    return updateTaskList(state, () => [])
  },

  [ACTIONS.TASK_CLEAR_INCREASED](state) {
    return updateTaskList(state, (tasks) => tasks.filter((task) => !isTaskSizeIncreased(task)))
  },

  [ACTIONS.TASK_UPDATE_OPTIONS](state, action: Action<{ id: string, options: IOptimizeOptions }>) {
    const { id, options } = action.payload

    return updateTaskItem(state, id, {
      options,
      optimized: undefined,
      status: TaskStatus.PENDING,
      saved: false,
    })
  },

  [ACTIONS.TASK_TOGGLE_PREVIEW](state, action: Action<string>) {
    const task = state.tasks.find((item) => item.id === action.payload)
    return task ? updateTaskItem(state, task.id, { previewPaused: !task.previewPaused }) : state
  },

  [ACTIONS.TASK_UPDATE_EXPORT](state, action: Action<{ id: string, exportExt: SupportedExt, firstFrameOnly?: boolean }>) {
    const { id, exportExt, firstFrameOnly } = action.payload
    const task = state.tasks.find((item) => item.id === id)
    if (!task) return state

    const options = getInitialTaskOptions(state.globals, task.image, exportExt)
    if (firstFrameOnly) options.firstFrameOnly = true
    return updateTaskItem(state, id, {
      options,
      optimized: undefined,
      status: TaskStatus.PENDING,
      saved: false,
    })
  },

  [ACTIONS.TASK_OPTIMIZE_START](state, action: Action<string>) {
    const id = action.payload
    return updateTaskItem(state, id, {
      status: TaskStatus.PROCESSING,
    })
  },

  [ACTIONS.TASK_OPTIMIZE_SUCCESS](state, action: Action<{ id: string, optimized: IImageFile }>) {
    const { id, optimized } = action.payload
    return updateTaskList(state, (tasks) => tasks.map((task) => {
      if (task.id !== id) return task

      // swap the unrenderable source url (heic) for the decoded preview
      const image = optimized.sourcePreviewUrl && task.image.url !== optimized.sourcePreviewUrl
        ? { ...task.image, url: optimized.sourcePreviewUrl }
        : task.image

      return {
        ...task,
        image,
        optimized,
        status: TaskStatus.DONE,
        saved: false,
      }
    }))
  },

  [ACTIONS.TASK_OPTIMIZE_FAIL](state, action: Action<string>) {
    const id = action.payload
    return updateTaskItem(state, id, {
      status: TaskStatus.FAIL,
    })
  },

  [ACTIONS.TASK_SAVED](state, action: Action<string[]>) {
    const savedIds = new Set(action.payload)
    return updateTaskList(state, (tasks) => tasks.map((task) => (
      task.optimized && savedIds.has(task.optimized.id)
        ? { ...task, saved: true }
        : task
    )))
  },

  [ACTIONS.OPTIONS_APPLY](state) {
    return updateTaskList(state, (list) => list.map((item) => ({
      ...item,
      options: getInitialTaskOptions(state.globals, item.image),
      optimized: undefined,
      status: TaskStatus.PENDING,
      saved: false,
    })))
  },

  [ACTIONS.OUTPUT_PREFERENCES](state, action: Action<Partial<IOutputPreferences>>) {
    const outputPreferences = { ...state.globals.outputPreferences, ...action.payload }
    storage.saveSettings({ outputPreferences })
    const next = updateGlobalsPartial(state, { outputPreferences })
    if (!!outputPreferences.vividHdr === !!state.globals.outputPreferences.vividHdr) return next
    return updateTaskList(next, (tasks) => tasks.map((task) => {
      if (!supportsHdr(task.image) || task.optimized?.isHdr) return task
      // Keep the task's manual quality, resize and format selections.
      const options = { ...task.options, vividHdr: outputPreferences.vividHdr || undefined }
      return {
        ...task, options, optimized: undefined, status: TaskStatus.PENDING, saved: false,
      }
    }))
  },

  [ACTIONS.TASK_SELECTED_ID_UPDATE](state, action: Action<string>) {
    return updateGlobalsPartial(state, {
      activeId: action.payload,
    })
  },

  [ACTIONS.APP_UPDATABLE](state, action: Action<IUpdateInfo>) {
    return updateGlobalsPartial(state, {
      updateInfo: action.payload,
    })
  },

  [ACTIONS.OPTIONS_VISIBLE_UPDATE](state, action: Action<boolean>) {
    return updateGlobalsPartial(state, {
      optionsVisible: action.payload,
    })
  },

  [ACTIONS.RESIZE_APPLY](state, action: Action<IResizeOptions>) {
    const resizeOptions = { ...action.payload, enabled: true }
    const newState = updateGlobalsPartial(state, { resizeOptions })
    return updateTaskList(newState, (list) => list.map((item) => ({
      ...item,
      options: { ...item.options, resize: resizeOptions },
      optimized: undefined,
      status: TaskStatus.PENDING,
      saved: false,
    })))
  },

  [ACTIONS.RESIZE_CLEAR](state) {
    const resizeOptions: IResizeOptions = { ...state.globals.resizeOptions, enabled: false }
    const newState = updateGlobalsPartial(state, { resizeOptions })
    return updateTaskList(newState, (list) => list.map((item) => {
      const { resize: omittedResize, ...optionsWithoutResize } = item.options
      return {
        ...item,
        options: optionsWithoutResize,
        optimized: undefined,
        status: TaskStatus.PENDING,
        saved: false,
      }
    }))
  },

  [ACTIONS.BUSY_CHANGE](state, action: Action<IBusyChange>) {
    const { kind, delta } = action.payload
    return updateGlobalsPartial(state, {
      busy: {
        ...state.globals.busy,
        [kind]: Math.max(0, state.globals.busy[kind] + delta),
      },
    })
  },

  [ACTIONS.DEFAULT_OPTIONS_UPDATE](state, action: Action<IDefaultOptionsPayload>) {
    const { ext, options } = action.payload
    const defaultOptions = {
      ...state.globals.defaultOptions,
      [ext]: options,
    }

    /**
     * save to localStorage
     */
    storage.saveOptions({ defaultOptions })

    return updateGlobalsPartial(state, {
      defaultOptions,
    })
  },
}, {
  tasks: [],
  globals: {
    optionsVisible: false,
    outputPreferences: {
      matrixEnabled: false,
      qualityMatrix: {},
      showOutputTotal: false,
      pdfDpi: 150,
      pdfWhiteBg: true,
      hdrPreview: true,
      ...storage.getSettings().outputPreferences,
    },
    defaultOptions: {
      gif: createOptimizeOptions(SupportedExt.gif),
      png: createOptimizeOptions(SupportedExt.png),
      jpg: createOptimizeOptions(SupportedExt.jpg),
      webp: createOptimizeOptions(SupportedExt.webp),
      avif: createOptimizeOptions(SupportedExt.avif),
      heic: createOptimizeOptions(SupportedExt.heic),
      bmp: createOptimizeOptions(SupportedExt.bmp),
      pdf: createOptimizeOptions(SupportedExt.pdf),
      raw: createOptimizeOptions(SupportedExt.raw),
      ...(savedDefaultOptions || {}),
    },
    ...(savedOptions ? otherSavedOptions : {}),
    resizeOptions: {
      enabled: false,
      mode: ResizeMode.LONG_EDGE,
      value: 1920,
    },
    busy: {
      [BusyKind.IMPORT]: 0,
      [BusyKind.SAVE]: 0,
    },
  },
}) as Reducer<IState, any>
