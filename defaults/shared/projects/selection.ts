// The standalone group has no saved path. Its stable key is only for
// selection and folding, never a project path or native session ID.
export const STANDALONE = "@standalone";
export const headerKey = (group: { path: string | null }) => group.path ?? STANDALONE;
