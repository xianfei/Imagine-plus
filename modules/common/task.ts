import {
  ITaskItem, IImageFile, IDefaultOptions, TaskStatus, supportsAnimation,
} from './types'

export const isTaskSavable = (task: ITaskItem): task is ITaskItem & { optimized: IImageFile } => (
  task.status === TaskStatus.DONE && !!task.optimized
)

export const isTaskSizeIncreased = ({ image, optimized }: ITaskItem) => (
  optimized && optimized.size >= image.size
)

export const defaultDropsAnimation = (image: IImageFile, defaults: IDefaultOptions) => (
  !!image.posterUrl && !supportsAnimation(defaults[image.ext]?.exportExt ?? image.ext)
)
