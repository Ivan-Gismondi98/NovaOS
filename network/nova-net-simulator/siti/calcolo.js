onmessage = async ({ data }) => {
  try {
    const { instance } = await WebAssembly.instantiateStreaming(fetch("/calcolo.wasm"));
    postMessage(instance.exports.somma(...data));
  } catch (error) {
    postMessage(String(error));
  }
};
