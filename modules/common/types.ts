// eslint-disable-next-line @typescript-eslint/ban-types
export type Empty = {}

/** minimal update descriptor (formerly electron-updater's UpdateInfo) */
export interface IUpdateInfo {
  version: string
}

export enum ResizeMode {
  LONG_EDGE = 'LONG_EDGE',
  SHORT_EDGE = 'SHORT_EDGE',
  SCALE = 'SCALE',
}

export interface IResizeOptions {
  enabled: boolean
  mode: ResizeMode
  value: number
}

export enum SupportedExt {
  gif = 'gif',
  png = 'png',
  jpg = 'jpg',
  webp = 'webp',
  avif = 'avif',
  heic = 'heic',
  bmp = 'bmp',
  pdf = 'pdf',
  raw = 'raw',
}

export const SupportedExtAlias: Record<string, SupportedExt> = {
  jpeg: SupportedExt.jpg,
}

export const enum TaskStatus {
  PENDING = 'PENDING',
  PROCESSING = 'PROCESSING',
  DONE = 'DONE',
  FAIL = 'FAIL',
}

export const enum IpcChannel {
  FILE_SELECT = 'FILE_SELECT',
  FOLDER_SELECT = 'FOLDER_SELECT',
  FILE_SELECTED = 'FILE_SELECTED',
  FILE_ADD = 'FILE_ADD',
  OPTIMIZE = 'OPTIMIZE',
  SAVE = 'SAVE',
  SAVED = 'SAVED',
  SYNC = 'SYNC',
  APP_UPDATE = 'APP_UPDATE',
  READY = 'READY',
  RESPONSE = 'RESPONSE',
  BUSY_CHANGE = 'BUSY_CHANGE',
}

export enum BusyKind {
  IMPORT = 'import',
  SAVE = 'save',
}

export interface IBusyChange {
  kind: BusyKind
  delta: 1 | -1
}

export const enum SaveType {
  OVER = 'OVER',
  NEW_NAME = 'NEW_NAME',
  NEW_DIR = 'NEW_DIR',
  SAVE_AS = 'SAVE_AS',
}

export interface IElectronResponse<T> {
  session: string
  error: string
  result: T
}

export interface IImageFile {
  id: string
  url: string
  size: number
  ext: SupportedExt
  originalName: string
  /** A displayable copy of the encoded still when the webview cannot render its format. */
  previewUrl?: string
  /** Static first-frame preview, present for animated files. */
  posterUrl?: string
  /** True when the image is RAW, >8-bit, or carries HDR / gain-map signaling. */
  isHdr?: boolean

  /**
   * displayable preview of the source image for formats the webview
   * cannot render (heic); carried on the optimize result and applied
   * to the source image's url by the reducer
   */
  sourcePreviewUrl?: string

  /** PDF page metadata when expanded from a multi-page PDF document */
  pageIndex?: number
  pageCount?: number
  pdfPagePoints?: [number, number]
  sourceId?: string
  sourcePath?: string
}

export interface IOptimizeOptions {
  firstFrameOnly?: boolean

  /** 2~256, for PNG and GIF */
  color?: number

  /** 10~100, for JPEG/WebP/AVIF/HEIC */
  quality?: number

  exportExt?: SupportedExt

  keepMetadata?: boolean

  progressive?: boolean

  keep10bit?: boolean
  vividHdr?: boolean

  resize?: IResizeOptions

  pdfDpi?: number

  pdfWhiteBg?: boolean
}

export interface ITaskItem {
  id: string
  image: IImageFile
  options: IOptimizeOptions
  previewPaused?: boolean
  optimized?: IImageFile
  status: TaskStatus
  /** true only after the current optimized result is written successfully */
  saved: boolean
}

export interface IOptimizeRequest {
  image: IImageFile
  options: IOptimizeOptions
  exportExt?: SupportedExt
}

export interface IBackendState {
  taskCount: number
  aloneMode: boolean
}

export const usesPalette = (ext: SupportedExt) => ext === SupportedExt.gif || ext === SupportedExt.png

export const supportsAnimation = (ext: SupportedExt) => usesPalette(ext) || ext === SupportedExt.webp || ext === SupportedExt.avif

export interface IDefaultOptions {
  gif: IOptimizeOptions
  jpg: IOptimizeOptions
  png: IOptimizeOptions
  webp: IOptimizeOptions
  avif: IOptimizeOptions
  heic: IOptimizeOptions
  bmp: IOptimizeOptions
  pdf: IOptimizeOptions
  raw: IOptimizeOptions
}

export type QualityMatrix = Partial<Record<SupportedExt, Partial<Record<SupportedExt, number>>>>

export interface IOutputPreferences {
  matrixEnabled: boolean
  qualityMatrix: QualityMatrix
  showOutputTotal: boolean
  pdfDpi?: number
  pdfWhiteBg?: boolean
  hdrPreview?: boolean
  vividHdr?: boolean
}

export interface IGlobals {
  outputPreferences: IOutputPreferences
  activeId?: string
  updateInfo?: IUpdateInfo
  optionsVisible: boolean
  defaultOptions: IDefaultOptions
  resizeOptions: IResizeOptions
  busy: Record<BusyKind, number>
}

export interface IState {
  tasks: ITaskItem[]
  globals: IGlobals
}

export type AsyncCall<Payload, Response> = (payload: Payload) => Promise<Response>

export interface RendererIpcPayload {
  [IpcChannel.READY]: null;
  [IpcChannel.FILE_ADD]: string[];
  [IpcChannel.FILE_SELECT]: null;
  [IpcChannel.FOLDER_SELECT]: null;
  [IpcChannel.SAVE]: {
    images: IImageFile[];
    type: SaveType;
  };
  [IpcChannel.SYNC]: IBackendState;
  setProgressBar: number;
  about: number;
  'store-set': { key: string, value: unknown };
  'store-get': { key: string, def?: unknown };
}

export interface MainIpcPayload {
  [IpcChannel.SAVE]: SaveType;
  [IpcChannel.SAVED]: string[];
  [IpcChannel.FILE_SELECTED]: IImageFile[];
  [IpcChannel.APP_UPDATE]: IUpdateInfo;
  [IpcChannel.BUSY_CHANGE]: IBusyChange;
}
