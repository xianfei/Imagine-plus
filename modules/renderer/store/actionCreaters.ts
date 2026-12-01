import { createAction } from 'redux-actions'
import {
  ACTIONS,
  IDefaultOptionsPayload,
} from './actions'
import {
  IImageFile,
  IOutputPreferences,
  IOptimizeOptions,
  IUpdateInfo,
  IResizeOptions,
  SupportedExt,
  IBusyChange,
} from '../../common/types'

export default {
  taskAdd: (images: IImageFile[], preserveAnimation = false) => ({
    type: ACTIONS.TASK_ADD, payload: images, meta: { preserveAnimation },
  }),

  taskDelete: createAction<string[]>(ACTIONS.TASK_DELETE),

  taskClear: createAction(ACTIONS.TASK_CLEAR),

  taskClearIncreased: createAction(ACTIONS.TASK_CLEAR_INCREASED),

  taskUpdateOptions: createAction<{
    id: string
    options: IOptimizeOptions
  }, string, IOptimizeOptions>(
    ACTIONS.TASK_UPDATE_OPTIONS,
    (id, options) => ({ id, options }),
  ),

  taskUpdateExport: (id: string, exportExt: SupportedExt, firstFrameOnly = false) => ({
    type: ACTIONS.TASK_UPDATE_EXPORT, payload: { id, exportExt, firstFrameOnly },
  }),

  togglePreview: createAction<string>(ACTIONS.TASK_TOGGLE_PREVIEW),

  taskOptimizeStart: createAction<string>(ACTIONS.TASK_OPTIMIZE_START),

  taskOptimizeSuccess: createAction<{ id: string, optimized: IImageFile }, string, IImageFile>(ACTIONS.TASK_OPTIMIZE_SUCCESS, (id, optimized) => ({ id, optimized })),

  taskOptimizeFail: createAction<string>(ACTIONS.TASK_OPTIMIZE_FAIL),

  taskSaved: createAction<string[]>(ACTIONS.TASK_SAVED),

  taskDetail: createAction<string | null>(ACTIONS.TASK_SELECTED_ID_UPDATE),

  appUpdateInfo: createAction<IUpdateInfo>(ACTIONS.APP_UPDATABLE),

  optionsVisible: createAction<boolean>(ACTIONS.OPTIONS_VISIBLE_UPDATE),

  defaultOptions: createAction<IDefaultOptionsPayload>(ACTIONS.DEFAULT_OPTIONS_UPDATE),

  outputPreferences: createAction<Partial<IOutputPreferences>>(ACTIONS.OUTPUT_PREFERENCES),

  optionsApply: createAction(ACTIONS.OPTIONS_APPLY),

  resizeApply: createAction<IResizeOptions>(ACTIONS.RESIZE_APPLY),

  resizeClear: createAction(ACTIONS.RESIZE_CLEAR),

  busyChange: createAction<IBusyChange>(ACTIONS.BUSY_CHANGE),
}
