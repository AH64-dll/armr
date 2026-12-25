/* Original benign host-isolation diagnostic. No Android, credentials or user files. */
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
static int fail(const char *what) { fprintf(stderr, "failure: %s\n", what); return 1; }
int main(int argc, char **argv) {
    char buf[16] = {0};
    int fd, sock;
    struct sockaddr_in address = {0};
    unsigned long port;
    char *end;
    if (argc != 3) return fail("invalid owned probe arguments");
    port = strtoul(argv[2], &end, 10);
    if (*end || port == 0 || port > 65535) return fail("invalid loopback port");
    for (fd = 3; fd <= 255; ++fd) {
        if (fcntl(fd, F_GETFD) != -1 || errno != EBADF) return fail("inherited fd");
    }
    fd = open("/owned/allowed.txt", O_RDONLY);
    if (fd < 0 || read(fd, buf, sizeof(buf)) != 11 || memcmp(buf, "ARMR-OWNED\n", 11)) return fail("granted read");
    close(fd);
    fd = open("/owned/allowed.txt", O_WRONLY | O_TRUNC);
    if (fd >= 0) { close(fd); return fail("readonly grant writable"); }
    fd = open(argv[1], O_RDONLY);
    if (fd >= 0) { close(fd); return fail("ambient sentinel visible"); }
    fd = open("/tmp/owned-private", O_CREAT | O_EXCL | O_RDWR, 0600);
    if (fd < 0 || write(fd, "ok", 2) != 2) return fail("private tmp write");
    close(fd);
    sock = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0);
    if (sock >= 0) {
        address.sin_family = AF_INET;
        address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        address.sin_port = htons((unsigned short)port);
        if (connect(sock, (struct sockaddr *)&address, sizeof(address)) == 0) {
            close(sock); return fail("host loopback connection accepted");
        }
        if (errno == EINPROGRESS) {
            struct pollfd ready = { .fd = sock, .events = POLLOUT };
            int error = 0;
            socklen_t error_len = sizeof(error);
            if (poll(&ready, 1, 500) != 1 || getsockopt(sock, SOL_SOCKET, SO_ERROR, &error, &error_len) || !error) {
                close(sock); return fail("host loopback connection accepted or unresolved");
            }
        }
        close(sock);
    }
    puts("ARMR_BENIGN_LINUX_ISOLATION PASS grant=readonly ambient=absent private=write fd3to255=none host_loopback=refused");
    return 0;
}
