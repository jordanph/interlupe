#include <IOKit/IOKitLib.h>
#include <IOKit/IOBSD.h>
#include <sys/disk.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>

// An IOMedia instance changes when a card is replaced, even when the BSD
// name, reader and capacity are identical.
uint64_t media_id(const char *name) {
    io_service_t media = IOServiceGetMatchingService(kIOMainPortDefault,
        IOBSDNameMatching(kIOMainPortDefault, 0, name));
    if (!media) return 0;
    uint64_t id = 0;
    kern_return_t status = IORegistryEntryGetRegistryEntryID(media, &id);
    IOObjectRelease(media);
    return status == KERN_SUCCESS ? id : 0;
}

int flush_disk(int fd) {
    return ioctl(fd, DKIOCSYNCHRONIZECACHE);
}

// The short-lived administrator process passes just the open device back.
// No image paths, file contents or UI code are handled as root.
union control {
    struct cmsghdr align;
    char bytes[CMSG_SPACE(sizeof(int))];
};

int pass_fd(int sock, int fd);

int send_disk(const char *name, uint64_t expected, const char *path) {
    struct sockaddr_un address = {.sun_family = AF_UNIX};
    if (strlcpy(address.sun_path, path, sizeof(address.sun_path)) >= sizeof(address.sun_path))
        return -1;
    int sock = socket(AF_UNIX, SOCK_STREAM, 0);
    if (sock < 0 || connect(sock, (struct sockaddr *)&address, sizeof(address))) return -1;
    char device[64];
    if (!expected || media_id(name) != expected ||
        snprintf(device, sizeof(device), "/dev/r%s", name) >= (int)sizeof(device)) return -1;
    int fd = open(device, O_RDWR | O_EXCL | O_NOFOLLOW);
    if (fd < 0 || media_id(name) != expected) return -1;

    return pass_fd(sock, fd);
}

int pass_fd(int sock, int fd) {
    union control control = {0};
    char byte = 1;
    struct iovec data = {&byte, 1};
    struct msghdr msg = {.msg_iov = &data, .msg_iovlen = 1,
        .msg_control = control.bytes, .msg_controllen = sizeof(control.bytes)};
    struct cmsghdr *header = CMSG_FIRSTHDR(&msg);
    header->cmsg_level = SOL_SOCKET;
    header->cmsg_type = SCM_RIGHTS;
    header->cmsg_len = CMSG_LEN(sizeof(int));
    memcpy(CMSG_DATA(header), &fd, sizeof(fd));
    return sendmsg(sock, &msg, 0) == 1 ? 0 : -1;
}

int receive_disk(int sock) {
    union control control = {0};
    char byte;
    struct iovec data = {&byte, 1};
    struct msghdr msg = {.msg_iov = &data, .msg_iovlen = 1,
        .msg_control = control.bytes, .msg_controllen = sizeof(control.bytes)};
    if (recvmsg(sock, &msg, 0) != 1) return -1;
    struct cmsghdr *header = CMSG_FIRSTHDR(&msg);
    if (!header || header->cmsg_level != SOL_SOCKET || header->cmsg_type != SCM_RIGHTS ||
        header->cmsg_len != CMSG_LEN(sizeof(int))) return -1;
    int fd;
    memcpy(&fd, CMSG_DATA(header), sizeof(fd));
    if (fcntl(fd, F_SETFD, FD_CLOEXEC) < 0) {
        close(fd);
        return -1;
    }
    return fd;
}
