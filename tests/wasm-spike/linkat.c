// Emscripten の仮想ファイルシステムにはハードリンクがなく、linkat は必ず EMLINK で失敗する。
// vc-render は「既存のファイルを上書きしない」保存に使うので、試作では排他的に作ったファイルへの写しで代える。
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>

int linkat(int from_dir, const char *from, int to_dir, const char *to, int flags) {
  (void)flags;
  int input = openat(from_dir, from, O_RDONLY);
  if (input < 0) {
    return -1;
  }
  int output = openat(to_dir, to, O_WRONLY | O_CREAT | O_EXCL, 0644);
  if (output < 0) {
    int saved = errno;
    close(input);
    errno = saved;
    return -1;
  }
  char buffer[4096];
  ssize_t count = 0;
  while ((count = read(input, buffer, sizeof buffer)) > 0) {
    if (write(output, buffer, (size_t)count) != count) {
      count = -1;
      break;
    }
  }
  close(input);
  close(output);
  return count < 0 ? -1 : 0;
}
