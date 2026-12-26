export const FILES_PER_BATCH = 100;
export const FILE_LIMIT = 3000;

export const availableFiles = (total: number) => Math.min(total, FILE_LIMIT);
export const fileBatches = (total: number) => Math.ceil(availableFiles(total) / FILES_PER_BATCH);
export const fileOffset = (batch: number, index: number) => (batch - 1) * FILES_PER_BATCH + index;
