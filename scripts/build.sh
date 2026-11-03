# cargo clean
cargo build --release
cargo xwin build --target x86_64-pc-windows-msvc --release


rm release/rschan-linux.7z
cd target/release
7z a ../../release/rschan-linux.7z rschan

rm release/rschan-win.7z
cd ../../target/x86_64-pc-windows-msvc/release
7z a ../../../release/rschan-win.7z rschan.exe

cd ../../../