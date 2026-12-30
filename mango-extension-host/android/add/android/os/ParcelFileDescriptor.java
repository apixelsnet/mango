package android.os;

import java.io.Closeable;
import java.io.File;
import java.io.FileDescriptor;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.RandomAccessFile;

/** An open file of this machine's. */
public class ParcelFileDescriptor implements Closeable {
    public static final int MODE_READ_ONLY = 0x10000000;
    public static final int MODE_WRITE_ONLY = 0x20000000;
    public static final int MODE_READ_WRITE = 0x30000000;
    public static final int MODE_CREATE = 0x08000000;
    public static final int MODE_TRUNCATE = 0x04000000;
    public static final int MODE_APPEND = 0x02000000;

    private final File file;
    private final RandomAccessFile open;

    private ParcelFileDescriptor(File file, RandomAccessFile open) {
        this.file = file;
        this.open = open;
    }

    public static ParcelFileDescriptor open(File file, int mode) throws FileNotFoundException {
        if ((mode & MODE_CREATE) == 0 && !file.exists()) throw new FileNotFoundException(file + " (No such file or directory)");
        RandomAccessFile open = new RandomAccessFile(file, (mode & MODE_WRITE_ONLY) == 0 ? "r" : "rw");
        try {
            if ((mode & MODE_TRUNCATE) != 0) open.setLength(0);
            if ((mode & MODE_APPEND) != 0) open.seek(open.length());
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
        return new ParcelFileDescriptor(file, open);
    }

    /** For the PDF reader. */
    public File file() {
        return file;
    }

    public FileDescriptor getFileDescriptor() {
        try {
            return open.getFD();
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
    }

    public long getStatSize() {
        return file.length();
    }

    @Override
    public void close() throws IOException {
        open.close();
    }
}
