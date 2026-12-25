/** Vite: the address of a file, rather than what is in it. */
declare module "*?url" {
  const url: string;
  export default url;
}
